import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import ConnectSheet from "./ConnectSheet";
import { GET_DOCKER } from "./container";
import Instructions, { forLines, GiveLines, useRulesLines, writtenFor } from "./Instructions";
import Musician from "./Musician";
import RoleMoreSheet from "./RoleMoreSheet";
import { assignMusicians } from "./band";
import {
  bringOverFind, containerOpen, fieldOf, folderSave, herdrFind, installTools, openLink, pickFolder, pickScript,
  setSetting, setTeamDefaults, startTeam, toolsFind, toolsSuggest, usageToday,
  type AgentKind, type Level, type Limit, type Lines, type Preset, type RoleDraft, type Settings, type Suggestion, type TeamDefaults, type TeamDraft, type TeamForm, type ToolItem,
  type UsageToday, type WaitFor,
} from "./bridge";
import BriefEditor, { guessKind } from "./BriefEditor";
import BringOver, { Notes } from "./BringOver";
import EditAgents, { agentLabel, GROUP_FROM, toolsWord, type Imported } from "./EditAgents";
import { useFolderSetup } from "./FolderSetup";
import HelpMeChoose from "./HelpMeChoose";
import InstallSheet from "./InstallSheet";
import { AGENT_KINDS, canContain, kindName } from "./kinds";
import { ownLines, sameLines } from "./agentLines";
import { clearDraft, loadDraft, saveDraft, type Saved } from "./newTeamDraft";
import { useContainers, useDraftEdit, useNewTeamOptions, useProjectCheck } from "./newTeamHooks";
import { type Describe, type Later, type TeamChange, code, folderMovesOn, folderUsable, keptWhen, laterLine, planLine, removeRole, restoreRole, type Removed, sizeLine, teamTitle, withDefaults } from "./newTeamSteps";
import Offline from "./Offline";
import PermissionsEditor, { defaultLevel, leads, levelAt, teamLevel } from "./PermissionsEditor";
import ProjectStep, { base } from "./ProjectStep";
import { folderSaveOn, remoteCheck, remoteMachines, startTeamOn } from "./remote";
import { fadeIn, fadeOut, turnPage } from "./setupFade";
import { USABLE } from "./SetupPage";
import SetupStage, { type SeatOnStage, type SetupScene } from "./SetupStage";
import type { Clis } from "./newTeamSteps";
import TaskStep, { SetupPage } from "./TaskStep";
import { addedAgents, jobNow, levelLine, sideParts } from "./teamMay";
import ToolPicker from "./ToolPicker";
import { PLAIN_TEXT, Dropdown, IconButton, InlineNote, Key, Segmented, Sheet, TextAction, TextField, withCode, Tooltip } from "./ui";
import Details, { splitDetail } from "./Details";
import { useSetupStatus } from "./useSetupStatus";
import "./NewTeam.css";
import { agentsCount, andList, errorText, taskTitle, tokens } from "./format";

const NAME = /^[a-z0-9-]+$/;
const BAD_NAME = "Names use lower-case letters, digits and dashes, and must differ.";
type Page = "task" | "team" | "other" | "bring";
/** A message below the visible part of the page scrolls into view when it appears. */
const intoView = (el: HTMLElement | null) => el?.scrollIntoView?.({ block: "nearest" });

/** The first agent name that breaks the brain's rule, by index (the brain checks again on Start). */
export function badName(roles: RoleDraft[]): number {
  return roles.findIndex((r, i) => !NAME.test(r.name) || roles.findIndex((x) => x.name === r.name) !== i);
}

/** New team, the second half of Paper "Setup flow": Task (4) → Team and start (5), with Choose a different team (5e), Bring your team over (3, 6) and the draft dialogs (8a, 8b). It owns the form and the start.
 *  clis: null until the service has said which are installed. onBack: where Task's Back goes (the Ready check, when
 *  the first-run pages open it); without it Task has no Back. */
/** The role's name if free, else role-2, role-3…: the name a new agent of that role gets. */
export const freeName = (kind: string, roles: Pick<RoleDraft, "name">[]) => {
  if (!roles.some((r) => r.name === kind)) return kind;
  let n = 2;
  while (roles.some((r) => r.name === `${kind}-${n}`)) n++;
  return `${kind}-${n}`;
};

const lastIn = <T extends Preset & { project?: string }>(l: T | null, folder: string) => (l && l.project === folder ? l : null);

export default function NewTeam({ clis, draft, on = null, onBack, retryMs = 3000, recheckMs = 3000, onClose, onStarted, onAddAgent, onDailyLimit, limits, settingsOpen }: {
  /** on: the machine it opens on, from Connect a machine; null: this Mac. */
  clis: Clis | null; draft?: TeamDraft | null; on?: string | null; onBack?: () => void; retryMs?: number; recheckMs?: number;
  onClose: () => void; onStarted?: (team: string) => void;
  /** Settings › daily limit, for Team and start's "Change" (Paper 5, 5h); without it the footer leaves the link off. */
  onDailyLimit?: () => void;
  /** This Mac's plan limits by agent kind, for the footer. */
  limits?: Record<string, Limit>;
  /** Settings lies over New team: the daily limit is read again once it closes. */
  settingsOpen?: boolean;
  /** The project already has a running team: add an agent to it instead (New team closes). */
  onAddAgent?: (team: string) => void;
}) {
  const { machine, setMachine, changeMachine, project, check, checkError, files, setFiles,
    folderNote, setFolderNote, verify, choose } = useProjectCheck(recheckMs);
  const [machines, setMachines] = useState<string[]>([]);
  const [there, setThere] = useState<Clis | null>(null); // the agents on that machine, once it answers
  const have = machine === null ? clis : there;
  const installed = AGENT_KINDS.filter((k) => have?.[k.id]).map((k) => [k.id, k.name] as const);
  const haveNow = useRef(have); // fit() reads the agents of now, not of the render that made it (the load effect runs once)
  haveNow.current = have;
  const setup = useSetupStatus(machine === null);
  const [page, showPage] = useState<Page>("task");
  const setPage = (to: Page) => { if (to !== page) turnPage(root.current); showPage(to); };
  const [script, setScript] = useState<string | null>(null); // the launch script chosen on the task page
  const { offline, presets, last, recent, loaded, models, kinds, perms, defaults, setDefaults, lines, setLines, jobs } = useNewTeamOptions(retryMs, (p, s) => {
    setPracticeOn({ ...(draft?.practices ?? p.practice_defaults ?? {}) });
    if (draft) return apply(draft);
    const first = p.presets.find((x) => x.id === "builder-reviewer") ?? p.presets[0];
    const all = lastIn(p.last, p.recent?.[0] ?? "") ?? first;
    if (all) { setChosen(all.id); setRoles(fit(all.roles, s?.defaults ?? null)); }
    if (on) changeMachine(on);
    else if (!loadDraft() && p.recent?.[0]) void use(p.recent[0]);
  });
  // the chosen machine didn't answer: kept apart from the folder check, which a chosen folder clears
  const [machineError, setMachineError] = useState("");
  const [task, setTask] = useState("");
  const [chosen, setChosen] = useState("");
  const [roles, setRoles] = useState<RoleDraft[]>([]);
  const [why, setWhy] = useState("");
  const [details, setDetails] = useState(false); // what an import left out, under the agents
  const [roleErrors, setRoleErrors] = useState<Record<number, string>>({});
  const [imported, setImported] = useState<Imported | null>(null);
  // The agent just removed, for Undo: also its brought-over cards and the team's reason. Gone once a name could clash.
  const [removed, setRemoved] = useState<(Removed & { cards: number[]; why: string; chosen: string }) | null>(null);
  const [practiceOn, setPracticeOn] = useState<Record<string, boolean>>({});
  const [startError, setStartError] = useState("");
  const [startDetail, setStartDetail] = useState("");
  // An agent's copy left with unsaved changes by an earlier run of this team: its folder, so they can be saved for review.
  const [dirtyCopy, setDirtyCopy] = useState<{ role: string; path: string } | null>(null);
  const [pending, setPending] = useState(false);
  const starting = useRef(false); // a second click before React re-renders must not start a second team
  // A setup left when the window closed. While it is in storage and not continued or discarded, nothing here saves over
  // it; 8a asks about it unless New team opened on an assistant's draft or an import.
  const [kept, setKept] = useState<Saved | null>(loadDraft);
  const [asking, setAsking] = useState(() => !draft && !!kept);
  const [dirty, setDirty] = useState(false); // the person entered or changed an answer: only then is there a draft to keep
  const touched = () => setDirty(true);
  const [leaving, setLeaving] = useState(false); // 8b
  useLayoutEffect(() => { if (!onBack) fadeIn(root.current!); }, []); // eslint-disable-line react-hooks/exhaustive-deps -- first run is in the evening already
  const [helping, setHelping] = useState(false);
  const [installing, setInstalling] = useState<{ agent: AgentKind; start: "install" | "signin" } | null>(null);
  const [briefOf, setBriefOf] = useState<number | null>(null);
  const [rulesOf, setRulesOf] = useState<number | null>(null);
  const [moreOf, setMoreOf] = useState<number | null>(null);
  const [instructionsOf, setInstructionsOf] = useState<number | null>(null);
  const [teamName, setTeamName] = useState(""); // Rename team; empty: the service names it after the project
  const [renaming, setRenaming] = useState<string | null>(null); // the name being typed
  const [renameError, setRenameError] = useState("");
  const [usage, setUsage] = useState<UsageToday | null>(null);
  const [online, setOnline] = useState(() => navigator.onLine);
  const [notNow, setNotNow] = useState<string[]>([]); // agents whose Connect Antigravity note was put away
  const [connecting, setConnecting] = useState(false);

  // Step 32's tool lists, per kind and per where the agent works; each agent without a choice gets its role's suggestion.
  const [tools, setTools] = useState<Record<string, ToolItem[]>>({});
  const [toolsOf, setToolsOf] = useState<number | null>(null);
  const [suggestedTools, setSuggested] = useState<Record<string, string[]>>({});
  const inFlight = useRef(new Set<string>());
  const toolsHere = machine === null && project ? project : "";
  const here = useRef(toolsHere);
  here.current = toolsHere;
  const own = (r: RoleDraft) => r.checkout === "branch" && !r.worktree;
  const listKey = (r: RoleDraft) => `${r.agent}|${own(r)}`;
  const suggestKey = (r: RoleDraft) => `${r.name}|${r.agent}|${r.kind ?? guessKind(r.name)}|${own(r)}`;
  const listsUsed = [...new Set(roles.map(listKey))].join(",");
  useEffect(() => { setTools({}); setSuggested({}); inFlight.current.clear(); }, [toolsHere]);
  useEffect(() => {
    if (!toolsHere) return;
    for (const key of listsUsed.split(",").filter(Boolean)) {
      if (tools[key] || inFlight.current.has(`find:${key}`)) continue;
      inFlight.current.add(`find:${key}`);
      const [kind, mine] = key.split("|");
      Promise.resolve(toolsFind(kind as AgentKind, toolsHere, mine === "true")).then((got) => {
        if (here.current === toolsHere) setTools((t) => ({ ...t, [key]: got?.items ?? [] }));
      }, () => {}).finally(() => inFlight.current.delete(`find:${key}`));
    }
  }, [toolsHere, listsUsed, tools]);
  useEffect(() => {
    for (const r of roles) {
      const key = suggestKey(r);
      if (!tools[listKey(r)]?.length || (r.tools_off !== undefined && key in suggestedTools) || inFlight.current.has(key)) continue;
      inFlight.current.add(key);
      Promise.resolve(toolsSuggest(r.kind ?? guessKind(r.name), r.agent, toolsHere, own(r))).then((ids) => {
        if (here.current !== toolsHere) return;
        setSuggested((s) => ({ ...s, [key]: ids ?? [] }));
        setRoles((rs) => rs.map((x) => (suggestKey(x) === key && x.tools_off === undefined ? { ...x, tools_off: ids ?? [], tools_new: true } : x)));
      }, () => {}).finally(() => inFlight.current.delete(key));
    }
  }, [roles, tools, toolsHere, suggestedTools]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Every agent gets an installed coding agent, a role and a level; a preset's or a suggestion's also gets Settings
   *  › Defaults for new teams (a draft or an import is taken as it is). */
  const fit = (rs: RoleDraft[], d: Settings["defaults"] | null = null) => rs.map((r0) => {
    const h = haveNow.current;
    const first = AGENT_KINDS.find((k) => h?.[k.id])?.id;
    const r = d ? withDefaults(r0, d, (k) => !!h?.[k as AgentKind], leads(r0.name, rs)) : r0;
    return { ...(h?.[r.agent] || !first ? r : { ...r, agent: first }),
      kind: r.kind !== undefined ? r.kind : guessKind(r.name), level: r.level ?? defaultLevel(r) };
  });

  useEffect(() => { if (have) setRoles((rs) => fit(rs)); }, [have?.claude, have?.codex]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    void Promise.resolve(remoteMachines()).then((ms) => setMachines((ms ?? []).map((m) => m.name)), () => {});
  }, []);
  // Another machine: its own agents, once it answers.
  useEffect(() => {
    setThere(null);
    setMachineError("");
    if (!machine) return;
    let gone = false;
    Promise.resolve(remoteCheck(machine)).then((c) => {
      if (!gone && c?.agents) setThere(Object.fromEntries(Object.entries(c.agents).map(([k, a]) => [k, !!a?.installed && !!a?.signed_in])) as Clis);
    }, (e) => !gone && setMachineError(`${machine} can’t be reached, so its agents can’t be listed. ${errorText(e)}`));
    return () => { gone = true; };
  }, [machine]);
  const { docker, builds, build } = useContainers(roles, page === "team", recheckMs);
  // The daily limit before the team exists (B3): read again each time Team and start shows.
  useEffect(() => {
    if (page !== "team" || machine !== null || settingsOpen) return;
    let gone = false;
    Promise.resolve().then(usageToday).then((u) => !gone && setUsage(u ?? null), () => !gone && setUsage(null));
    return () => { gone = true; };
  }, [page, machine, settingsOpen]);
  useEffect(() => {
    const on = () => setOnline(navigator.onLine);
    window.addEventListener("online", on);
    window.addEventListener("offline", on);
    return () => { window.removeEventListener("online", on); window.removeEventListener("offline", on); };
  }, []);

  /** An assistant's draft or an import: the whole form, which opens at Team and start once its folder passes. */
  function apply(d: TeamDraft) {
    setTask((t) => d.task || t); // an import with no task keeps the one typed here
    setRoles(fit(d.roles));
    setChosen("");
    setWhy(d.why);
    newTeam();
    setRoleErrors({});
    setImported(d.from === "herdr" || d.from === "bringover"
      ? { notes: d.notes ?? [], running: d.running, from: d.from, tool: d.tool, label: d.label, scripts: d.scripts,
          allow_scripts: d.allow_scripts, cards: d.cards }
      : null);
    if (d.project) void use(d.project, true);
    else setPage("task");
  }

  /** A folder chosen: checked; a draft's folder opens Team and start once it passes, else stays on Task. */
  const use = async (p: string, toTeam = false) => {
    const c = await choose(p);
    setPage(toTeam && c && folderMovesOn(c) ? "team" : "task");
  };
  const folder = useFolderSetup(project, machine || undefined, check?.setup ? "first" : check?.uncommitted || check?.private ? "unsaved" : false);

  // Closing the window keeps the draft; Start and Discard clear it.
  useEffect(() => {
    if (project && loaded && dirty && !kept) saveDraft(snapshot());
  }, [machine, project, task, roles, chosen, practiceOn, teamName, page, loaded, kept, dirty]); // eslint-disable-line react-hooks/exhaustive-deps
  const snapshot = (): Saved => ({ machine, project, task, roles, chosen, practices: practiceOn, name: teamName, at: page === "task" ? "task" : "team" });
  const resume = () => {
    if (!kept) return;
    setKept(null);
    setAsking(false);
    setDirty(true);
    setMachine(kept.machine);
    setTask(kept.task);
    setRoles(kept.roles);
    newTeam();
    setChosen(kept.chosen);
    setPracticeOn(kept.practices);
    setTeamName(kept.name ?? "");
    void use(kept.project, kept.at === "team");
  };
  /** "Same as last time" belongs to its own folder: in another, the team starts from the ready-made one, so the last
   *  team's briefs (which can hold its own first task) never reach agents working on something else. */
  const leaveLast = (p: string) => {
    if (!last || chosen !== last.id || lastIn(last, p)) return;
    const first = presets.find((x) => x.id === "builder-reviewer") ?? presets[0];
    if (first) { setChosen(first.id); setRoles(fit(first.roles, defaults ?? null)); newTeam(); }
  };
  const takeFolder = (p: string) => { touched(); leaveLast(p); void use(p); };
  /** "Choose another folder" under the field: the picker, or the path field of another machine, whose folders this Mac
   *  can't show. The reason stays until a folder is chosen. */
  const otherFolder = () => {
    if (machine) return root.current?.querySelector<HTMLElement>("[aria-label='Project folder']")?.focus();
    void pickFolder().then((p) => { if (p) takeFolder(p); }, (e) => setFolderNote(errorText(e)));
  };
  /** Same as last time for another task or project: a brief it brought that nobody changed here can hold the last task's own
   *  steps, which the screen doesn't show, so that agent starts from its role's brief (row 50). */
  const ownBrief = (r: RoleDraft): RoleDraft => {
    const from = lastIn(last, project);
    const was = last?.roles.find((x) => x.name === r.name);
    const standard = r.kind ? kinds[r.kind]?.brief : undefined;
    const sameTask = !!from && task.trim() === (from.task ?? "").trim();
    return was && standard && !sameTask && r.brief === was.brief ? { ...r, brief: standard } : r;
  };
  const discardKept = () => { clearDraft(); setKept(null); setAsking(false); };

  const leave = () => { fadeOut("cancel"); onClose(); };
  const cancel = () => (project && dirty ? setLeaving(true) : leave());
  const root = useRef<HTMLDivElement>(null);
  const escape = useRef(() => {});
  escape.current = () => {
    if (asking || leaving) return;
    if (page === "other") setPage("team");
    else if (page !== "bring") cancel();
  };
  const startKey = useRef<HTMLSpanElement>(null); // Team and start's keys
  useEffect(() => { if (page === "team" && !asking) startKey.current?.querySelector<HTMLElement>(`.ui-key-primary${USABLE}`)?.focus({ preventScroll: true }); }, [page, asking]); // focus starts on the ivory key
  const undoKey = useRef<HTMLSpanElement>(null);
  useEffect(() => { if (removed) undoKey.current?.querySelector("button")?.focus(); }, [removed]); // after the closing panel hands focus back
  const enter = useRef<(() => void) | null>(null); // Return presses the page's ivory key (gap 3 A5)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || document.querySelector("[aria-modal='true'], .settings")) return; // a sheet, or Settings over New team
      if (root.current?.closest("[hidden]")) return; // First run keeps New team mounted while another page shows
      if (e.key === "Escape") escape.current();
      const t = e.target as HTMLElement | null;
      if (e.key === "Enter" && enter.current && !t?.closest?.("button, input, textarea, select, a, [role='menu'], [contenteditable='true']")) {
        e.preventDefault();
        enter.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const edit = (i: number, change: Partial<RoleDraft>) => {
    const was = roles[i];
    const old = was.name;
    // A name that only says its role ("builder-2") follows a new role, so the name and the heading stay true.
    const named = /^(planner|builder|reviewer|tester)(-\d+)?$/.exec(old);
    if (change.kind && change.name === undefined && named && named[1] !== change.kind) change = { ...change, name: freeName(change.kind, roles.filter((_, j) => j !== i)) };
    const renamed = change.name !== undefined && change.name !== old;
    // Model names belong to one coding agent: switching goes back to its defaults, and to its own tools.
    if (change.agent && change.agent !== roles[i].agent) change = { ...change, model: null, effort: null, tools_off: undefined, tools_new: undefined,
      share_signin: false, container: !!roles[i].container && canContain(change.agent) };
    setRoles((now) => {
      // "Improve with …" answers late, to the row as it was: by then the agent may be gone, or have another brief.
      const at = now[i]?.name === old ? i : now.findIndex((r) => r.name === old);
      if (at < 0 || (change.brief !== undefined && now[at].brief !== was.brief)) return now;
      return now.map((r, j) => (j === at ? { ...r, ...change } : renamed && r.parent === old ? { ...r, parent: change.name! } : r));
    });
    if (renamed) {
      setImported((d) => d && { ...d, cards: d.cards?.map((c) => (c.role === old ? { ...c, role: change.name! } : c)) });
      setRemoved(null);
    }
    setRoleErrors({});
    touched();
  };
  /** Another team on screen: the last change's report and the removed agent's Undo belong to the one before. */
  const newTeam = () => { edits.reset(); setRemoved(null); };
  const remove = (i: number) => {
    const { roles: left, removed: gone } = removeRole(roles, i);
    edits.reset();
    setRoles(left);
    const cards = (imported?.cards ?? []).flatMap((c, j) => (c.role === gone.role.name ? [j] : []));
    setImported((d) => d && { ...d, cards: d.cards?.map((c, j) => (cards.includes(j) ? { ...c, role: null } : c)) });
    setRemoved({ ...gone, cards, why, chosen });
    setWhy("");
    setChosen("");
    // Panels and errors are held by the agent's place, which has changed.
    setMoreOf(null);
    setInstructionsOf(null);
    setBriefOf(null);
    setRulesOf(null);
    setToolsOf(null);
    setRoleErrors({});
    setStartError("");
    setDirtyCopy(null);
    touched();
  };
  const putBack = () => {
    if (!removed) return;
    setRoles((now) => restoreRole(now, { ...removed, role: fit([removed.role])[0] })); // the machine may be another by now
    setImported((d) => d && { ...d, cards: d.cards?.map((c, j) => (removed.cards.includes(j) ? { ...c, role: removed.role.name } : c)) });
    setWhy(removed.why);
    setChosen(removed.chosen);
    setRemoved(null);
    setRoleErrors({});
    touched();
  };
  const add = () => {
    // the builder role's own job, not a preset's (the one-agent preset's builder "does the whole task")
    const builder = kinds.builder;
    // It reports to the team's lead, which sends it work: a second top agent would get the whole task or none.
    const lead = roles.find((r) => !r.parent)?.name ?? null;
    // the same coding agent, model and effort as the first: the person's own pick there beats the saved defaults
    const like = roles[0];
    const level = teamLevel(roles) ?? undefined; // the whole team's, when it has one
    setRoles([...roles, fit([{ level, name: freeName("builder", roles), agent: like?.agent ?? installed[0]?.[0] ?? "claude",
      model: like?.model ?? null, effort: like?.effort ?? null, job: builder?.job ?? "Builds one piece at a time",
      checkout: "branch", parent: lead, brief: builder?.brief ?? "", kind: "builder" }], like ? null : defaults ?? null)[0]]);
    setRemoved(null);
    setWhy(""); // the sentence was about the team as suggested
    setChosen("");
    touched();
  };
  const saveDefaults = (d: Partial<TeamDefaults>) => {
    const next = { agent: null, model: null, level: null, container: false, ...defaults, ...d };
    setDefaults(next);
    void Promise.resolve(setTeamDefaults(next)).catch((e) => setStartError(errorText(e)));
  };
  /** The person's own lines of an agent: those it has here, else the ones they saved for its role. */
  const kindOf = (r: RoleDraft) => (r.kind !== undefined ? r.kind : guessKind(r.name));
  const linesOf = (r: RoleDraft): Lines | null => r.lines ?? lines[kindOf(r) ?? ""] ?? null;
  const saveLines = (kind: string, l: Lines) => {
    setLines({ ...lines, [kind]: l });
    void Promise.resolve(setSetting(`lines.${kind}`, ownLines(l))).catch((e) => setStartError(errorText(e)));
  };
  const setLevel = (to: Level) => {
    setRoles(roles.map((r) => ({ ...r, level: levelAt(to, r, roles), ...(to !== "full" && { secrets: undefined }) })));
    setRoleErrors({});
    touched();
  };
  const asked = useRulesLines(instructionsOf === null ? null : { roles: forLines(roles), practices: practiceOn, project });
  const pick = (p: Preset) => {
    setImported(null);
    setChosen(p.id);
    setRoles(fit(p.roles, defaults ?? null));
    setWhy("");
    newTeam();
    setRoleErrors({});
    setPage("team");
    touched();
  };
  const suggested = (s: Suggestion) => {
    setRoles(fit(s.roles, defaults ?? null));
    setWhy(s.why);
    newTeam();
    setImported(null);
    setChosen("");
    setRoleErrors({});
    setPage("team");
    touched();
  };
  const form = () => ({ project, task: task.trim(), roles, practices: practiceOn });
  // The change list names settings as the agents card's chips do.
  const describe: Describe = { label: (r) => agentLabel(r, models), level: (r) => r.level ?? defaultLevel(r),
    kind: kindOf, tools: (r) => toolsWord(tools[listKey(r)], r) };
  const edits = useDraftEdit({ team: { roles, why, chosen }, form, installed, fit, defaults, describe, touched,
    replace: (to) => { setRoles(to.roles); setWhy(to.why); setChosen(to.chosen); setRemoved(null); } });
  const { words, setWords, changing, changeError, report, changeTeam, editors, editor } = edits;

  // Who can't start yet, and why: a coding agent not signed in waits at its sign-in; one that runs in a container
  // can't start without Docker Desktop, so it is left out of this start.
  const status = machine === null ? setup.status : null;
  const box = (r: RoleDraft) => (r.container ? docker[r.agent] : undefined);
  const noDocker = (r: RoleDraft) => { const b = box(r); return !!b && !(b.tool && b.running && b.image_ready); };
  const signedOut = (r: RoleDraft) => !!status?.agents[r.agent] && !status.agents[r.agent]!.signed_in;
  /** B3: an agent that can't start yet starts with the team and waits; the runtime starts it once this is met. */
  const waitFor = (r: RoleDraft): WaitFor | null => (noDocker(r) ? { kind: "docker" } : signedOut(r) ? { kind: "signin", agent: r.agent } : null);
  const later: Later[] = roles.filter((r) => waitFor(r)).map((r) => {
    const b = box(r);
    return { name: r.name, once: !noDocker(r) ? `${kindName(r.agent)} is signed in` : !b!.tool ? "Docker Desktop is installed"
      : !b!.running ? "Docker Desktop is running" : `the ${kindName(r.agent)} container is built` };
  });
  const added = addedAgents(roles, practiceOn);
  const startCount = roles.length - later.length; // "Start 3 agents" counts those that start now
  // Antigravity without Assieme's team tools still starts; it gets them once connected (Paper 5d).
  const unlinked = roles.filter((r) => r.agent === "antigravity" && status?.agents.antigravity?.installed && status.agents.antigravity.connected === false);

  const compose = (): TeamForm => {
    // origin: Activity records the import, with its Undo
    const brought = imported ? {
      ...(imported.from === "bringover" && { scripts: imported.scripts ?? {}, allow_scripts: imported.allow_scripts ?? [],
        // an own-words change can drop an agent; the brain doesn't check a card's agent, so it would belong to nobody it knows
        cards: (imported.cards ?? []).map((c) => (roles.some((r) => r.name === c.role) ? c : { ...c, role: null })) }),
      origin: { tool: imported.tool ?? "herdr", label: imported.label ?? base(project) },
    } : {};
    return { ...form(), roles: roles.map((r) => ({ ...ownBrief(r), lines: linesOf(r) ?? {}, wait_for: waitFor(r) })), ...brought,
      ...(teamName.trim() ? { name: teamName.trim() } : {}),
      ...((check?.uncommitted || check?.private) && files.include && files.private.length ? { private_files: files.private } : {}) };
  };
  // The team as it is on screen now, or none once the person went back or is asked about leaving: saving the files takes a while.
  const onScreen = useRef<() => TeamForm | null>(compose);
  onScreen.current = () => (page === "team" && !leaving ? compose() : null);
  useEffect(() => () => { onScreen.current = () => null; }, []);
  const start = async () => {
    if (starting.current) return;
    const bad = badName(roles);
    if (bad >= 0) return setRoleErrors({ [bad]: BAD_NAME });
    starting.current = true;
    setPending(true);
    setStartError("");
    setStartDetail("");
    setDirtyCopy(null);
    try {
      // The unsaved files now, not at Continue: later edits to them are included too.
      if (check?.uncommitted) {
        const how = files.include ? { without: files.without } : { leaveOut: true };
        await (machine ? folderSaveOn(project, machine, how) : folderSave(project, how));
      }
      const f = onScreen.current();
      if (!f) return;
      const started = await (machine ? startTeamOn(f, machine) : startTeam(f));
      if (!kept) clearDraft(); // a kept draft the person didn't continue stays for next time
      fadeOut("start");
      onStarted?.(started.team);
      onClose();
    } catch (e) {
      const { field, message: m } = fieldOf(e);
      if (field === "project") { setFolderNote(m); setPage("task"); }
      else if (field === "name") { setRenameError(m); setRenaming(teamName); }
      else if (field.startsWith("role:")) setRoleErrors({ [Number(field.slice(5))]: m });
      else {
        // The message by itself; git's words or a path go under Details.
        const { message: said, detail } = splitDetail(m);
        const dirty = /^(.+)'s copy has changes that aren't saved yet/.exec(said);
        if (dirty && detail) {
          setDirtyCopy({ role: dirty[1], path: detail });
          setStartError(`${dirty[1]}'s copy has changes from an earlier run that aren't saved yet. Save them to review later, or remove them, then start again.`);
        } else setStartError(said);
        setStartDetail(detail);
      }
    } finally {
      starting.current = false;
      setPending(false);
    }
  };
  // Commits the copy's leftover changes on its own branch (they show up for review), then starts again.
  const saveDirtyCopy = async () => {
    if (!dirtyCopy) return;
    try {
      await (machine ? folderSaveOn(dirtyCopy.path, machine) : folderSave(dirtyCopy.path));
    } catch (e) {
      setStartError(errorText(e));
      setStartDetail("");
      setDirtyCopy(null);
      return;
    }
    await start();
  };
  const checkAgain = async () => {
    if (!imported) return;
    try {
      const still = imported.from === "herdr"
        ? (await herdrFind()).teams.some((t) => t.running && (t.label === imported.running || t.label === imported.label))
        : (await bringOverFind()).projects.some((p) => p.label === imported.label && p.running);
      // as it is now: an agent may have a new name, or the import may be gone, since the check began
      if (!still) setImported((d) => d && d.label === imported.label ? { ...d, running: null } : d);
    } catch (e) {
      setStartError(errorText(e));
    }
  };

  /** Its job is one a role or a ready-made team comes with. */
  const builtIn = (r: RoleDraft) => [...Object.values(kinds), ...presets.flatMap((p) => p.roles)].some((x) => x.job === r.job);
  const seats = assignMusicians(roles.map((r) => ({ kind: r.kind ?? guessKind(r.name), musician: r.musician })));
  const onStage: SeatOnStage[] = roles.map((r, i) => ({ role: r.name, instrument: seats[i].musician, blocked: { docker: "needs Docker", signin: "needs a sign-in" }[waitFor(r)?.kind as string] }));
  const scene: SetupScene = kept && asking ? { at: "kept" }
    : leaving && page !== "task" ? { at: "discard", seats: onStage }
    : pending ? { at: "start", seats: onStage }
    : page === "task" ? { at: "task", later: !!last }
    : page === "other" ? { at: "task", reading: helping }
    : { at: "team", seats: onStage, imported: !!imported?.running };
  const stage = <SetupStage scene={scene} />;
  const step = page === "task" || page === "bring" ? "task" : "team";
  const name = base(project);
  const asker = installed[0]?.[0] === "codex" ? "Codex" : "Claude Code";

  let body: React.ReactNode;
  enter.current = null;
  if (offline) body = <SetupPage step={step} onCancel={leave}><div className="setup-body"><Offline afterMs={0} /></div></SetupPage>;
  else if (page === "bring") body = (
    <BringOver script={script} onClose={() => setPage("task")} onImported={(d) => apply(d)} />
  );
  else if (page === "task") body = (
    <TaskStep first={!last} position={onBack ? "3 of 4 · Task" : undefined} task={task} onTask={(t) => { setTask(t); touched(); }} project={project} stage={stage}
      canContinue={!!project && folderUsable(check)}
      chips={<ProjectStep machines={machines} machine={machine} project={project} recent={machine ? [] : recent}
        onMachine={(m) => {
          if (m === machine) return;
          changeMachine(m); touched();
        }}
        onUse={takeFolder} onError={setFolderNote} onBringOver={() => { setScript(null); setPage("bring"); }}
        onScript={() => void pickScript().then((p) => { if (p) { setScript(p); setPage("bring"); } }, (e) => setFolderNote(errorText(e)))} />}
      folder={project || folderNote || machineError ? { check, error: folderNote || machineError || checkError, setup: folder,
        onChoose: otherFolder, onInstallTools: () => void installTools().catch((e) => setFolderNote(errorText(e))),
        onSaved: (goOn) => void verify(project, true).then((c) => goOn && task.trim() && folderUsable(c) && setPage("team")), files, onFiles: setFiles, onAddAgent } : null}
      onContinue={() => setPage("team")} onSkip={() => { setTask(""); setPage("team"); touched(); }}
      onBack={onBack} onCancel={cancel} />
  );
  else if (page === "other") body = (
    <HelpMeChoose presets={presets} last={lastIn(last, project)} project={project} task={task} machine={machine} agent={installed[0]?.[0] ?? "claude"}
      stage={stage} onHelping={setHelping} onPick={pick} onSuggested={suggested} onBack={() => setPage("team")} onCancel={cancel} />
  );
  else {
    const where = machine ?? "This Mac";
    const tool = imported?.tool ?? "herdr";
    // a hover text where the line shows less than the task; the browser's own where only its width cuts it
    const cut = task.trim().replace(/\.$/, "") !== taskTitle(task);
    const taskText = <p className="team-task" tabIndex={cut ? 0 : undefined} title={cut ? undefined : task.trim() || undefined}>{taskTitle(task) || "No task"}</p>;
    const taskLine = (
      <div className="team-about">
        <div className="team-block">
          {cut ? <Tooltip text={task.trim()}>{taskText}</Tooltip> : taskText}
          <IconButton icon="edit" aria-label="Edit the task" onClick={() => setPage("task")} />
        </div>
        <div className={`team-block project${imported ? " imported" : ""}`}>
          <p><code>{name}</code> on {where}</p>
          {!imported && <IconButton icon="edit" aria-label="Change the project" onClick={() => setPage("task")} />}
        </div>
      </div>
    );
    const keepName = () => { if (renaming === null) return; setTeamName(renaming.trim()); setRenaming(null); setRenameError(""); touched(); };
    const title = (
      <div className="team-title">
        {renaming !== null
          ? <TextField className="team-rename" aria-label="Team name" value={renaming} onChange={setRenaming} error={renameError} mono autoFocus
              onBlur={keepName} onKeyDown={(e) => {
                if (e.key === "Enter") { e.preventDefault(); keepName(); }
                if (e.key === "Escape") { e.preventDefault(); setRenaming(null); setRenameError(""); }
              }} />
          : <h1>{teamName ? <code>{teamName}</code> : imported ? <><code>{imported.label ?? name}</code>{` from ${tool}`}</> : teamTitle(roles)}</h1>}
        {renaming === null && <IconButton icon="edit" aria-label="Rename team" onClick={() => setRenaming(teamName)} />}
      </div>
    );
    const level = teamLevel(roles);
    const head = (
      <div className="agent-card-head">
        <span className="agent-card-level">{withCode(levelLine(roles))}</span>
        <Segmented label="What this team may do" value={level ?? ""} onChange={(to) => setLevel(to as Level)}
          options={[{ value: "safe", label: "Safe" }, { value: "trusted", label: "Trusted" }, { value: "full", label: "Full control" }]} />
      </div>
    );
    const parts = sideParts(roles, machine === null ? jobs : null);
    const side = (
      <aside className="team-side" aria-label="What Assieme does for this team">
        <div className="team-side-title">What Assieme does for this team</div>
        {parts.map((p, i) => (
          <div key={p.title} className="team-side-part"><b>{p.title}</b><span>{withCode(p.text)}
            {i === 0 && <>{" "}<TextAction size="sm" onClick={() => setInstructionsOf(Math.max(0, roles.findIndex((r) => !r.parent)))}>Read the instructions</TextAction></>}</span></div>
        ))}
      </aside>
    );
    const blocked = !!imported?.running;
    // The footer (Paper 5, 5d, 5g, 5h): the plans, the daily limit, then who starts later; or the one reason Start is off.
    const change = (label: string) => onDailyLimit && <TextAction onClick={onDailyLimit}>{label}</TextAction>;
    const today = machine === null ? usage : null; // another machine has its own plans and limit
    const plan = machine === null ? planLine(roles, limits ?? {}) : null;
    const one = !!plan && !plan.includes("left. "); // one plan and the limit share a line; two plans need a line of their own
    const capped = today?.limit;
    const limit = today && (capped != null
      ? <span className="limit-line">
          <span>
            {one && <>{withCode(plan.replace(/\.$/, ""))} · </>}
            <Tooltip text={`The team pauses until midnight if it uses ${tokens(capped)} tokens today`}>
              <span className="daily-limit" tabIndex={0}>{`Daily limit: ${tokens(capped)} tokens`}</span>
            </Tooltip>
          </span>
          {onDailyLimit && <IconButton icon="edit" aria-label="Change the daily limit" onClick={onDailyLimit} />}
        </span>
      : <span>{one && <>{withCode(plan)} </>}No daily limit. {change("Set a limit…")}</span>);
    const spend: ReactNode[] = [!(one && limit) && plan && withCode(plan), limit];
    const leftOut = imported?.from === "bringover" ? imported.notes ?? [] : []; // a herdr team showed these on the page before
    const needNet = [...new Set(roles.map((r) => kindName(r.agent)))];
    const signins = [...new Set(roles.map((r) => waitFor(r)).flatMap((w) => (w?.kind === "signin" ? [w.agent] : [])))];
    const offlineNow = machine === null && !online;
    const reached = !!today?.reached;
    const signinOnly = !startCount && signins.length > 0 && later.every((l) => waitFor(roles.find((r) => r.name === l.name)!)?.kind === "signin");
    const linked = unlinked.length ? `Until Antigravity is connected, ${andList(unlinked.map((r) => code(r.name)))} ${unlinked.length === 1 ? "runs" : "run"} without team tools.` : "";
    const rest = [laterLine(later), linked, sizeLine(roles.length + added, GROUP_FROM)].filter(Boolean).join(" ");
    const lines: ReactNode[] = blocked ? [...spend, `Once the team stops in ${tool}, you can start its ${agentsCount(roles.length + added)} here.`]
      : offlineNow ? [<span className="warn">This Mac is offline.</span>,
          `${andList(needNet)} need${needNet.length === 1 ? "s" : ""} the internet. Start turns on again when the connection is back.`]
      : reached ? [<span className="warn">{`Daily limit reached: ${tokens(today!.used)} of ${tokens(today!.limit ?? today!.used)} tokens used today.`}</span>,
          <span>{"Agents can start after midnight, or once you raise the limit. "}{change("Change limit…")}</span>]
      : signinOnly ? [<span className="warn">{`${andList(signins.map(kindName))} ${signins.length === 1 ? "isn’t" : "aren’t"} signed in on this Mac.`}</span>,
          <span>{"Sign in to start these agents. "}<TextAction onClick={() => setInstalling({ agent: signins[0], start: "signin" })}>Sign in</TextAction></span>]
      : [...spend, rest && withCode(rest)];
    const startOn = !blocked && !offlineNow && !reached && startCount > 0 && !pending && !changing;
    const startLabel = `Start ${agentsCount((blocked ? roles.length : startCount) + added)}`;
    enter.current = startOn && page === "team" ? () => void start() : null;
    const footer = <>
      <span className="setup-foot-note">
        {lines.filter(Boolean).map((l, i) => <span key={i}>{l}</span>)}
        {leftOut.length > 0 && <TextAction size="sm" aria-expanded={details} onClick={() => setDetails(!details)}>{details ? "Hide details" : "Show details"}</TextAction>}
      </span>
      <span className="setup-foot-keys" ref={startKey}>
        <Key onClick={() => setPage("other")}>Choose a different team</Key>
        <Key kind="primary" disabled={!startOn} onClick={() => void start()}>
          {pending ? <span className="keeps-width" data-widest={startLabel}>Starting…</span> : startLabel}</Key>
      </span>
    </>;
    // the card's last line: the action alone, why on hover
    const offer = (why: string, label: string, act: () => void) => <Tooltip text={why}><TextAction size="sm" onClick={act}>{label}</TextAction></Tooltip>;
    const steward = (on: boolean, label: string) => offer("A steward answers the agents’ routine questions for you", label,
      () => { setPracticeOn({ ...practiceOn, steward: on }); touched(); });
    const reviewer = roles.findIndex((r) => (r.kind ?? guessKind(r.name)) === "reviewer");
    const foot = roles.some(noDocker) ? null
      : practiceOn.steward === true ? steward(false, "Remove the steward")
      // the lead answers the others at Full control
      : roles.length >= 4 && level !== "full" && !roles.some((r) => r.name === "steward") ? steward(true, "Add a steward")
      : reviewer >= 0 && have?.codex && roles.every((r) => r.agent !== "codex")
        ? offer("A second coding agent catches different mistakes", "Use Codex for the reviewer", () => edit(reviewer, { agent: "codex" }))
      : null;
    // What an agent waits for, in its own row (Paper 5b, 5d); one that needs both Docker and a sign-in says Docker first.
    const say = (tone: "needs" | "neutral", note: Omit<Parameters<typeof InlineNote>[0], "tone">) =>
      <div role={tone === "needs" ? "alert" : "status"}><InlineNote tone={tone} {...note} /></div>;
    const noteOf = (r: RoleDraft, i: number): ReactNode => {
      const { tool, running } = box(r) ?? {};
      if (noDocker(r)) {
        if (running && builds[r.agent]?.address) return say("neutral", { text: "Building the container…" });
        const off = `With the container off, \`${r.name}\` can read other files on this Mac.`;
        return say("needs", {
          title: tool && running ? undefined : `Docker Desktop isn’t ${tool ? "running" : "installed"}, so \`${r.name}\` can’t start yet`,
          text: tool && running ? `${builds[r.agent]?.error ?? `\`${r.name}\`’s container isn’t built yet. The first time, it downloads about 1.5 GB.`} ${off}` : off,
          actions: <>
            <Key size="sm" onClick={() => edit(i, { container: false, share_signin: false })}>Turn off the container</Key>
            {!tool ? <TextAction size="sm" onClick={() => void openLink(GET_DOCKER)}>Install Docker Desktop…</TextAction>
              : !running ? <TextAction size="sm" onClick={() => void Promise.resolve(containerOpen()).catch((e) => setStartError(errorText(e)))}>Open Docker</TextAction>
              : <TextAction size="sm" onClick={() => void build(r.agent)}>Download and build</TextAction>}
          </>,
        });
      }
      if (signedOut(r)) return say("needs", { beside: true, text: `${kindName(r.agent)} isn’t signed in on this Mac, so \`${r.name}\` can’t start yet.`,
        actions: <Key size="sm" onClick={() => setInstalling({ agent: r.agent, start: "signin" })}>Sign in</Key> });
      if (unlinked.includes(r) && !notNow.includes(r.name)) return say("neutral", { beside: true, text: `Connect Antigravity to give \`${r.name}\` access to Assieme’s team tools.`,
        actions: <><Key size="sm" onClick={() => setConnecting(true)}>Connect</Key>
          <TextAction size="sm" onClick={() => setNotNow([...notNow, r.name])}>Not now</TextAction></> });
      return null;
    };
    const notes = Object.fromEntries(roles.map((r, i) => [r.name, noteOf(r, i)]));
    body = (
      <SetupPage step="team" stage={stage} position={imported ? "Bring your team over" : onBack ? "4 of 4 · Team" : undefined}
        onBack={() => { setStartError(""); setPage("task"); }} onCancel={cancel} footer={footer}>
        <div className={`team-body${roles.length >= GROUP_FROM && !report ? " fit" : ""}`}>
          <div className={`team-main${report ? " changed" : ""}`}>
            <div className="team-head">
              {title}
              {taskLine}
            </div>
            {/* Only Start waits for the other tool: the team can be changed meanwhile (Paper "5 blocked"). */}
            {blocked && say("needs", { beside: true,
              text: imported.from === "herdr" ? `${code(imported.running!)} is still running in ${tool}. Stop it there; Start stays off until it has stopped.` : imported.running!,
              actions: <Key size="sm" onClick={() => void checkAgain()}>Check again</Key> })}
            {/* The answer replaces every agent, so none can be changed while it is on its way. */}
            <div inert={changing} style={{ display: "contents" }}>
              <EditAgents roles={roles} seats={seats} installed={have ?? {}} models={models} kinds={kinds} tools={tools} listKey={listKey}
                changed={report?.changed ?? []} notes={notes} roleErrors={roleErrors} foot={foot} first={!last} jobOf={(r) => jobNow(r, roles, builtIn(r))}
                head={head}
                onEdit={edit} onAdd={add} onMore={setMoreOf} onInstall={(k) => setInstalling({ agent: k, start: "install" })}
                onRules={setRulesOf} onToolPicker={setToolsOf} onDefaults={saveDefaults} />
            </div>
            <div className="own-words">
              <input {...PLAIN_TEXT} aria-label="Change the team in your own words" value={words} disabled={changing}
                placeholder="Change the team in your own words, for example “add a tester”"
                onChange={(e) => setWords(e.target.value)} onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), void changeTeam())} />
              {changing ? <span className="own-words-hint">{`${editor?.[1] ?? asker} is changing the team…`}</span> : <>
                {editors.length > 1
                  ? <Dropdown size="inline" label="Changes made by" value={editor![0]} options={editors.map(([value, label]) => ({ value, label }))} onChange={edits.pickEditor} />
                  : <span className="own-words-hint">{editor?.[1] ?? asker}</span>}
                {words.trim() && <span className="own-words-hint">Return ↵</span>}</>}
            </div>
            {details && leftOut.length > 0 && <div ref={intoView} className="team-notes"><Notes notes={leftOut} /></div>}
            {changeError && <p ref={intoView} className="row-error" role="alert">{changeError}</p>}
            {report && <ChangeList by={report.by} changes={report.changes} busy={changing} onUndo={edits.undoChange} />}
            {removed && (
              <div className="change-list"><div className="change-head">
                <b role="status">You removed <code>{removed.role.name}</code></b>
                {/* The panel it was removed from is gone: focus goes to the way back. */}
                <span ref={undoKey}><Key size="xs" disabled={changing} onClick={putBack}>Undo</Key></span>
              </div></div>
            )}
            {startError && <div className="row-error" role="alert">{startError} <Details text={startDetail} /></div>}
            {dirtyCopy && (
              <div className="row-error-keys">
                <Key size="sm" disabled={changing} onClick={() => void saveDirtyCopy()}>Save them for review and start</Key>
              </div>
            )}
          </div>
          {side}
        </div>
      </SetupPage>
    );
  }

  const reading = instructionsOf === null ? undefined : roles[instructionsOf];
  const alike = reading && kindOf(reading) ? roles.filter((r) => r !== reading && kindOf(r) === kindOf(reading)) : [];
  return (
    <div ref={root} className={onBack ? "newteam-root" : "evening newteam-root"}>{/* in first run FirstRun's wrapper has the colours, so they blend from the step before */}
      {body}
      {kept && asking && loaded && (
        <div className="evening" data-colours={step}>{/* the evening at once: the page behind it still comes in brown */}
        <Sheet title={draftTitle(keptWhen(kept.savedAt))} onClose={() => setAsking(false)}
          actions={<><Key onClick={discardKept}>Discard and start over</Key><Key kind="primary" onClick={resume}>Continue</Key></>}>
          <p>{kept.task || <>No task yet, in <code>{base(kept.project)}</code>.</>}</p>
        </Sheet>
        </div>
      )}
      {leaving && <KeepDraft name={name} onDiscard={() => { if (!kept) clearDraft(); leave(); }} onStay={() => setLeaving(false)}
        replaces={kept && (kept.project !== project || (kept.machine ?? null) !== (machine ?? null)) ? base(kept.project) : null}
        onKeep={() => { saveDraft(snapshot()); leave(); }} />}
      {moreOf !== null && roles[moreOf] && (
        <RoleMoreSheet role={roles[moreOf]} roles={roles} musician={seats[moreOf].musician} project={project}
          ownJob={!builtIn(roles[moreOf])}
          installed={have ?? {}} models={models} tools={tools} listKey={listKey} onInstall={(k) => setInstalling({ agent: k, start: "install" })}
          onToolPicker={() => setToolsOf(moreOf)} onDefaults={saveDefaults}
          onRemove={roles.length > 1 ? () => remove(moreOf) : undefined}
          onEdit={(c) => edit(moreOf, c)} onBrief={() => setBriefOf(moreOf)} onInstructions={() => setInstructionsOf(moreOf)} onClose={() => setMoreOf(null)} />
      )}
      {reading && (
        <Instructions key={reading.name} title={<>Instructions for <code>{reading.name}</code></>} subtitle="It reads this text before it starts. Edit, add or delete any line."
          icon={<Musician instrument={seats[instructionsOf!].musician} state="idle" role={reading.name} noDot />} who={writtenFor({ ...reading, kind: kindOf(reading) }, roles)}
          brief={reading.brief} onBrief={(brief) => edit(instructionsOf!, { brief })} lines={linesOf(reading)} onLines={(l) => edit(instructionsOf!, { lines: l })}
          asked={asked} name={reading.name} onClose={() => setInstructionsOf(null)} links={<>
            {alike.length > 0 && <GiveLines lines={linesOf(reading)} theirs={linesOf(alike.find((r) => !sameLines(linesOf(r), linesOf(reading))) ?? alike[0])}
              label={`Use for ${andList(alike.map((r) => r.name))} too`} given={`${andList(alike.map((r) => r.name))} ${alike.length === 1 ? "has" : "have"} the same lines.`}
              onGive={() => { setRoles(roles.map((r) => (alike.includes(r) ? { ...r, lines: linesOf(reading) ?? {} } : r))); touched(); }} />}
            {kindOf(reading) && <GiveLines lines={linesOf(reading)} theirs={lines[kindOf(reading)!]} label={`Save as default for new ${kindOf(reading)}s`}
              given={`Default for new ${kindOf(reading)}s.`} onGive={() => saveLines(kindOf(reading)!, linesOf(reading) ?? {})} />}
          </>} />
      )}
      {briefOf !== null && roles[briefOf] && perms && (
        <BriefEditor role={roles[briefOf]} roles={roles} project={project} installed={installed} kinds={kinds} table={perms} asker={asker}
          onCancel={() => setBriefOf(null)} onSave={(c) => { edit(briefOf, c); setBriefOf(null); }} />
      )}
      {rulesOf !== null && roles[rulesOf] && perms && (
        <PermissionsEditor role={roles[rulesOf]} roles={roles} project={project} table={perms} asker={asker}
          onCancel={() => setRulesOf(null)} onSave={(c) => { edit(rulesOf, c); setRulesOf(null); }} />
      )}
      {toolsOf !== null && roles[toolsOf] && tools[listKey(roles[toolsOf])] && (
        <ToolPicker items={tools[listKey(roles[toolsOf])]!} roleName={roles[toolsOf].name}
          roleKind={roles[toolsOf].kind ?? guessKind(roles[toolsOf].name)} kindName={kindName(roles[toolsOf].agent)}
          value={{ tools_off: roles[toolsOf].tools_off ?? [], tools_new: roles[toolsOf].tools_new ?? true }}
          suggested={suggestedTools[suggestKey(roles[toolsOf])] ?? []}
          onClose={() => setToolsOf(null)} onDone={(v) => { edit(toolsOf, v); setToolsOf(null); }} />
      )}
      {connecting && <ConnectSheet command={setup.status?.agents.antigravity?.connect_command} onClose={() => setConnecting(false)}
        onConnected={() => setConnecting(false)} />}
      {installing && <InstallSheet agent={installing.agent} start={installing.start} status={setup.status} machine={machine ?? undefined}
        onClose={() => setInstalling(null)} />}
    </div>
  );
}

/** Paper 5c "What changed": under the own-words field, a row per change with what it was and what it is now. */
function ChangeList({ by, changes, busy, onUndo }: { by: string; changes: TeamChange[]; busy: boolean; onUndo: () => void }) {
  return (
    <section className="change-list" aria-label="What changed">
      <div className="change-head">
        <b>{changes.length ? `${by} made ${changes.length === 1 ? "1 change" : `${changes.length} changes`}` : "The team is the same"}</b>
        <Key size="xs" disabled={busy} onClick={onUndo}>Undo</Key>
      </div>
      {changes.map((c, i) => (
        <div className="change-row" key={i}>
          <span className="change-tag"><span>{c.tag}</span></span>
          <div className="change-text">
            <span><code>{c.name}</code>{c.tag === "Changed" ? `’s ${c.what}` : `, ${c.what}`}</span>
            <span className="change-detail">
              {c.from && c.to ? <>{c.from}{" → "}<span className="now">{c.to}</span></> : c.from ? <s>{c.from}</s> : c.to}
            </span>
          </div>
        </div>
      ))}
    </section>
  );
}

/** 8a's question, from `keptWhen`: "today", "yesterday", "on 12 November" or "earlier". */
const draftTitle = (when: string) => when === "today" || when === "yesterday" ? `Continue ${when}’s draft?`
  : when === "earlier" ? "Continue the earlier draft?" : `Continue the draft from ${when.slice("on ".length)}?`;

/** 8b: leaving with Cancel or Escape keeps the answers as a draft unless the person discards them. A centred 440 sheet;
 *  × and Escape keep setting up. */
function KeepDraft({ name, replaces, onDiscard, onStay, onKeep }: { name: string; replaces: string | null; onDiscard: () => void; onStay: () => void; onKeep: () => void }) {
  return (
    <Sheet title="Keep this team as a draft?" close onClose={onStay}
      actions={<><Tooltip text={`Removes your answers for \`${name}\``}><Key onClick={onDiscard}>Discard</Key></Tooltip>
        <Key kind="primary" onClick={onKeep}>Keep as draft</Key></>}>
      <p>Your project’s files stay as they are.{replaces && <> It replaces the draft kept for <code>{replaces}</code>.</>}</p>
    </Sheet>
  );
}
