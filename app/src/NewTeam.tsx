import { useEffect, useRef, useState } from "react";
import { GET_DOCKER } from "./container";
import RoleMoreSheet from "./RoleMoreSheet";
import { assignMusicians } from "./band";
import {
  bringOverFind, checkProject, containerBuild, folderSave, containerOpen, containerStatus, draftEdit, fieldOf, getSettings, herdrFind, installTools, openLink, pickScript,
  herdrImport, setTeamDefaults, startTeam, suggestTeam, teamPresets, toolsFind, toolsSuggest,
  type AgentKind, type ContainerState, type KindInfo, type ModelOptions, type PermissionTable, type Practices, type Preset,
  type ProjectCheck, type RoleDraft, type Settings, type Suggestion, type TeamDefaults, type TeamDraft, type ToolItem,
} from "./bridge";
import BriefEditor, { guessKind } from "./BriefEditor";
import BringOver from "./BringOver";
import EditAgents, { agentLabel, type Imported } from "./EditAgents";
import { useFolderSetup } from "./FolderSetup";
import HelpMeChoose from "./HelpMeChoose";
import InstallSheet from "./InstallSheet";
import { AGENT_KINDS, kindName } from "./kinds";
import { clearDraft, loadDraft, saveDraft, type Saved } from "./newTeamDraft";
import { editReport, startingRoles, type Describe, type TeamChange, folderMovesOn, keptWhen, planNote, teamSummary, teamTitle, withDefaults, type Waiting } from "./newTeamSteps";
import Musician from "./Musician";
import Offline from "./Offline";
import PermissionsEditor, { defaultLevel } from "./PermissionsEditor";
import ProjectStep, { base } from "./ProjectStep";
import { checkProjectOn, remoteCheck, remoteMachines, startTeamOn, suggestTeamOn } from "./remote";
import SetupStage, { type SeatOnStage, type SetupScene } from "./SetupStage";
import type { Clis } from "./newTeamSteps";
import TaskStep, { SetupPage } from "./TaskStep";
import TeamRules, { rulesOn } from "./TeamRules";
import ToolPicker from "./ToolPicker";
import { PLAIN_TEXT, Key, MenuButton, MenuItem, Segmented, Sheet, TextAction } from "./ui";
import Details, { splitDetail } from "./Details";
import useModal from "./useModal";
import { useSetupStatus } from "./useSetupStatus";
import "./NewTeam.css";
import { agentsCount, errorText, lowerFirst } from "./format";

const NAME = /^[a-z0-9-]+$/;
/** Which agent changes a team in your own words, when both are installed: the one picked last. */
const EDITOR_KEY = "assieme.team-editor";
const BAD_NAME = "Names use lower-case letters, digits and dashes, and must differ.";
const WHY: Record<string, string> = {
  "one-agent": "one agent works through the task on its own.",
  "builder-reviewer": "one agent builds, and a second checks each change before you see it.",
  full: "a planner splits the work for 3 builders, a reviewer and a tester.",
};
type Page = "task" | "team" | "other" | "rules" | "bring";
const REVIEW = [["every", "Every change"], ["end", "At the end"], ["decide", "Decide for me"]] as const;
const PRIORITY = [["lean", "Fewer tokens"], ["fast", "Faster"], ["decide", "Decide for me"]] as const;

/** The first agent name that breaks the brain's rule, by index (the brain checks again on Start). */
export function badName(roles: RoleDraft[]): number {
  return roles.findIndex((r, i) => !NAME.test(r.name) || roles.findIndex((x) => x.name === r.name) !== i);
}

/** New team, the second half of Paper "Setup flow": Task (4) → Team and start (5), with Other teams (5e), Team rules
 *  (5f), Bring your team over (3, 6) and the draft dialogs (8a, 8b). It owns the form and the start.
 *  clis: null until the service has said which are installed. onBack: where Task's Back goes (the Ready check, when
 *  the first-run pages open it); without it Task has no Back. */
/** The role's name if free, else role-2, role-3…: the name a new agent of that role gets. */
export const freeName = (kind: string, roles: Pick<RoleDraft, "name">[]) => {
  if (!roles.some((r) => r.name === kind)) return kind;
  let n = 2;
  while (roles.some((r) => r.name === `${kind}-${n}`)) n++;
  return `${kind}-${n}`;
};

/** The last team started, with the folder it worked in and its task. */
type LastTeam = Preset & { project?: string; task?: string };
const lastIn = (l: LastTeam | null, folder: string) => (l && l.project === folder ? l : null);

export default function NewTeam({ clis, draft, onBack, retryMs = 3000, recheckMs = 3000, onClose, onStarted, onAddAgent }: {
  clis: Clis | null; draft?: TeamDraft | null; onBack?: () => void; retryMs?: number; recheckMs?: number;
  onClose: () => void; onStarted?: (team: string) => void;
  /** The project already has a running team: add an agent to it instead (New team closes). */
  onAddAgent?: (team: string) => void;
}) {
  const [machine, setMachine] = useState<string | null>(null); // null: this Mac
  const [machines, setMachines] = useState<string[]>([]);
  const [there, setThere] = useState<Clis | null>(null); // the agents on that machine, once it answers
  const have = machine === null ? clis : there;
  const installed = AGENT_KINDS.filter((k) => have?.[k.id]).map((k) => [k.id, k.name] as const);
  const haveNow = useRef(have); // fit() reads the agents of now, not of the render that made it (the load effect runs once)
  haveNow.current = have;
  const setup = useSetupStatus(machine === null);
  const [page, setPage] = useState<Page>("task");
  const [offline, setOffline] = useState(false);
  const [presets, setPresets] = useState<Preset[]>([]);
  const [last, setLast] = useState<LastTeam | null>(null);
  const [recent, setRecent] = useState<string[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [practices, setPractices] = useState<Practices | null>(null);
  const [models, setModels] = useState<ModelOptions | null>(null);
  const [kinds, setKinds] = useState<Record<string, KindInfo>>({});
  const [perms, setPerms] = useState<PermissionTable | null>(null);
  const [defaults, setDefaults] = useState<Settings["defaults"]>(undefined);
  const [project, setProject] = useState("");
  const [check, setCheck] = useState<ProjectCheck | null>(null);
  const [checkError, setCheckError] = useState("");
  // the chosen machine didn't answer: kept apart from the folder check, which a chosen folder clears
  const [machineError, setMachineError] = useState("");
  const [without, setWithout] = useState(false); // Continue without the unsaved files
  const latest = useRef(0); // only the newest folder check may change what is shown
  const [task, setTask] = useState("");
  const [chosen, setChosen] = useState("");
  const [roles, setRoles] = useState<RoleDraft[]>([]);
  const [why, setWhy] = useState("");
  const [roleErrors, setRoleErrors] = useState<Record<number, string>>({});
  const [imported, setImported] = useState<Imported | null>(null);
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
  const [helping, setHelping] = useState(false);
  const [installing, setInstalling] = useState<{ agent: AgentKind; start: "install" | "signin" } | null>(null);
  const [briefOf, setBriefOf] = useState<number | null>(null);
  const [rulesOf, setRulesOf] = useState<number | null>(null);
  const [moreOf, setMoreOf] = useState<number | null>(null);
  const [words, setWords] = useState("");
  const [changing, setChanging] = useState(false);
  const [changeError, setChangeError] = useState("");
  const [report, setReport] = useState<{ changes: TeamChange[]; changed: string[]; by: string; undo: { roles: RoleDraft[]; why: string;
    chosen: string; answers: { review: string; priority: string } } } | null>(null);
  const [editorPick, setEditorPick] = useState(() => localStorage.getItem(EDITOR_KEY));
  const [answers, setAnswers] = useState<{ review: string; priority: string }>({ review: "", priority: "" });
  const [docker, setDocker] = useState<Partial<Record<AgentKind, ContainerState>>>({});
  const [folderNote, setFolderNote] = useState("");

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
    const r = d ? withDefaults(r0, d, (k) => !!h?.[k as AgentKind]) : r0;
    return { ...(h?.[r.agent] || !first ? r : { ...r, agent: first }),
      kind: r.kind !== undefined ? r.kind : guessKind(r.name), level: r.level ?? defaultLevel(r) };
  });

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () => Promise.all([teamPresets(), Promise.resolve(getSettings()).catch(() => null)]).then(([p, s]) => {
      if (stopped) return;
      setOffline(false);
      setPresets(p.presets);
      setLast(p.last);
      setRecent(p.recent ?? []);
      setPractices(p.practices);
      setModels(p.models);
      setKinds(p.kinds ?? {});
      setPerms(p.permissions ?? null);
      setDefaults(s?.defaults);
      setPracticeOn({ ...(draft?.practices ?? p.practice_defaults ?? {}) });
      if (draft) apply(draft);
      else {
        const first = p.presets.find((x) => x.id === "builder-reviewer") ?? p.presets[0];
        const all = lastIn(p.last, p.recent?.[0] ?? "") ?? first;
        if (all) { setChosen(all.id); setRoles(fit(all.roles, s?.defaults ?? null)); }
        if (!loadDraft() && p.recent?.[0]) void use(p.recent[0]);
      }
      setLoaded(true);
    }, () => {
      if (stopped) return;
      setOffline(true);
      timer = setTimeout(load, retryMs);
    });
    void load();
    return () => { stopped = true; clearTimeout(timer); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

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
  // Containers need Docker Desktop running and the container built: asked again every few seconds on Team and start.
  const boxed = [...new Set(roles.filter((r) => r.container).map((r) => r.agent))].join(",");
  useEffect(() => {
    if (!boxed || page !== "team") return;
    let stopped = false;
    const ask = () => {
      for (const k of boxed.split(",") as AgentKind[])
        Promise.resolve(containerStatus(k)).then((st) => { if (!stopped && st) setDocker((d) => ({ ...d, [k]: st })); }, () => {});
    };
    ask();
    const t = setInterval(ask, recheckMs);
    return () => { stopped = true; clearInterval(t); };
  }, [boxed, page, recheckMs]);

  /** An assistant's draft or an import: the whole form, which opens at Team and start once its folder passes. */
  function apply(d: TeamDraft) {
    setTask((t) => d.task || t); // an import with no task keeps the one typed here
    setRoles(fit(d.roles));
    setChosen("");
    setWhy(d.why);
    setReport(null);
    setRoleErrors({});
    setImported(d.from === "herdr" || d.from === "bringover"
      ? { notes: d.notes ?? [], running: d.running, from: d.from, tool: d.tool, label: d.label, scripts: d.scripts,
          allow_scripts: d.allow_scripts, cards: d.cards }
      : null);
    if (d.project) void use(d.project, true);
    else setPage("task");
  }

  /** keep: leave the shown result in place until the new one arrives (after a save). */
  const verify = async (p: string, keep = false, on = machine): Promise<ProjectCheck | null> => {
    const id = ++latest.current;
    setCheckError("");
    if (!keep) setCheck(null);
    try {
      const c = await (on ? checkProjectOn(p, on) : checkProject(p));
      if (id !== latest.current) return null;
      setCheck(c);
      return c;
    } catch (e) {
      if (id === latest.current) setCheckError(errorText(e));
      return null;
    }
  };
  /** A folder chosen: checked; a draft's folder opens Team and start once it passes, else stays on Task. */
  const use = async (p: string, toTeam = false) => {
    setProject(p);
    setWithout(false);
    setFolderNote("");
    const c = await verify(p);
    setPage(toTeam && c && folderMovesOn(c) ? "team" : "task");
  };
  const folder = useFolderSetup(project, machine || undefined, !!check?.setup);

  // Developer tools install in Apple's own window, and a running team is stopped from its menu: ask again until done.
  useEffect(() => {
    if (!(check?.tools || check?.running_team) || !project) return;
    let stopped = false;
    let asking = false;
    const timer = setInterval(async () => {
      if (asking) return;
      asking = true;
      const id = latest.current;
      try {
        const c = await (machine ? checkProjectOn(project, machine) : checkProject(project));
        if (!stopped && id === latest.current) setCheck(c);
      } catch { /* the next tick asks again */ }
      asking = false;
    }, recheckMs);
    return () => { stopped = true; clearInterval(timer); };
  }, [check?.tools, check?.running_team, project, machine, recheckMs]);

  // Closing the window keeps the draft; Start and Discard clear it.
  useEffect(() => {
    if (project && loaded && dirty && !kept) saveDraft(snapshot());
  }, [machine, project, task, roles, chosen, practiceOn, page, loaded, kept, dirty]); // eslint-disable-line react-hooks/exhaustive-deps
  const snapshot = (): Saved => ({ machine, project, task, roles, chosen, practices: practiceOn, at: page === "task" ? "task" : "team" });
  const resume = () => {
    if (!kept) return;
    setKept(null);
    setAsking(false);
    setDirty(true);
    setMachine(kept.machine);
    setTask(kept.task);
    setRoles(kept.roles);
    setChosen(kept.chosen);
    setPracticeOn(kept.practices);
    void use(kept.project, kept.at === "team");
  };
  /** "Same as last time" belongs to its own folder: in another, the team starts from the ready-made one, so the last
   *  team's briefs (which can hold its own first task) never reach agents working on something else. */
  const leaveLast = (p: string) => {
    if (!last || chosen !== last.id || lastIn(last, p)) return;
    const first = presets.find((x) => x.id === "builder-reviewer") ?? presets[0];
    if (first) { setChosen(first.id); setRoles(fit(first.roles, defaults ?? null)); }
  };
  /** Same as last time for another task: a brief it brought that nobody changed here can hold the last task's own
   *  steps, which the screen doesn't show, so that agent starts from its role's brief (row 50). */
  const ownBrief = (r: RoleDraft): RoleDraft => {
    const from = lastIn(last, project);
    const was = from?.roles.find((x) => x.name === r.name);
    const standard = r.kind ? kinds[r.kind]?.brief : undefined;
    const sameTask = task.trim() === (from?.task ?? "").trim();
    return was && standard && !sameTask && r.brief === was.brief ? { ...r, brief: standard } : r;
  };
  const discardKept = () => { clearDraft(); setKept(null); setAsking(false); };

  const cancel = () => (project && dirty ? setLeaving(true) : onClose());
  const root = useRef<HTMLDivElement>(null);
  const escape = useRef(() => {});
  escape.current = () => {
    if (asking || leaving) return;
    if (page === "rules" || page === "other") setPage("team");
    else if (page !== "bring") cancel();
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector("[aria-modal='true']")) return;
      if (root.current?.closest("[hidden]")) return; // First run keeps New team mounted while another page shows
      escape.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const edit = (i: number, change: Partial<RoleDraft>) => {
    const old = roles[i].name;
    // A name that only says its role ("builder-2") follows a new role, so the name and the heading stay true.
    const named = /^(planner|builder|reviewer|tester)(-\d+)?$/.exec(old);
    if (change.kind && change.name === undefined && named && named[1] !== change.kind) change = { ...change, name: freeName(change.kind, roles.filter((_, j) => j !== i)) };
    const renamed = change.name !== undefined && change.name !== old;
    // Model names belong to one coding agent: switching goes back to its defaults, and to its own tools.
    if (change.agent && change.agent !== roles[i].agent) change = { ...change, model: null, effort: null, tools_off: undefined, tools_new: undefined };
    setRoles(roles.map((r, j) => (j === i ? { ...r, ...change } : renamed && r.parent === old ? { ...r, parent: change.name! } : r)));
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
    setRoles([...roles, fit([{ name: freeName("builder", roles), agent: like?.agent ?? installed[0]?.[0] ?? "claude",
      model: like?.model ?? null, effort: like?.effort ?? null, job: builder?.job ?? "Builds one piece at a time",
      checkout: "branch", parent: lead, brief: builder?.brief ?? "", kind: "builder" }], like ? null : defaults ?? null)[0]]);
    touched();
  };
  const saveDefaults = (d: Partial<TeamDefaults>) => {
    const next = { agent: null, model: null, level: null, container: false, ...defaults, ...d };
    setDefaults(next);
    void Promise.resolve(setTeamDefaults(next)).catch((e) => setStartError(errorText(e)));
  };
  const pick = (p: Preset) => {
    setImported(null);
    setChosen(p.id);
    setRoles(fit(p.roles, defaults ?? null));
    setWhy("");
    setReport(null);
    setRoleErrors({});
    setPage("team");
    touched();
  };
  const suggested = (s: Suggestion) => {
    setRoles(fit(s.roles, defaults ?? null));
    setWhy(s.why);
    setImported(null);
    setChosen("");
    setRoleErrors({});
    setPage("team");
    touched();
  };
  const form = () => ({ project, task: task.trim(), roles, practices: practiceOn });
  // The change list names settings as the agents card's chips do.
  const describe: Describe = { label: (r) => agentLabel(r, models), level: (r) => r.level ?? defaultLevel(r),
    kind: (r) => (r.kind !== undefined ? r.kind : guessKind(r.name)) };
  // Who changes the team in your own words: Claude Code or Codex, the one you picked last when both are installed.
  const editors = installed.filter(([id]) => id === "claude" || id === "codex");
  const editor = editors.find(([id]) => id === editorPick) ?? editors[0];
  const pickEditor = (id: string) => { localStorage.setItem(EDITOR_KEY, id); setEditorPick(id); };
  const undoChange = () => { if (!report) return; const u = report.undo; setRoles(u.roles); setWhy(u.why); setChosen(u.chosen); setAnswers(u.answers); setReport(null); };

  /** 5c: the team changed in the person's own words; the card says what changed, with Undo. */
  const changeTeam = async () => {
    if (!words.trim() || changing) return;
    setChanging(true);
    setChangeError("");
    const before = roles;
    try {
      const d = await draftEdit(form(), words.trim(), editor?.[0]);
      // A new agent starts from Settings › Defaults for new teams; an agent already here keeps what the words left it.
      const after = d.roles.map((x) => fit([x], before.some((o) => o.name === x.name) ? null : defaults ?? null)[0]);
      setRoles(after);
      setReport({ ...editReport(before, after, describe), by: editor?.[1] ?? "Assieme", undo: { roles: before, why, chosen, answers } });
      touched();
      setWhy(d.why || why);
      setChosen("");
    } catch (e) {
      setChangeError(fieldOf(e).message);
    } finally {
      setChanging(false);
    }
  };
  /** 5c's two questions: each answer asks for a team that fits, as Help me choose does. */
  const answer = async (next: { review: string; priority: string }) => {
    const was = answers;
    setAnswers(next);
    setChanging(true);
    setChangeError("");
    const before = roles;
    try {
      const a = { project, size: task.trim() ? "" : "feature", review: next.review === "end" ? "end" : "every",
        budget: next.priority === "fast" ? "fast" : "lean", ...(task.trim() ? { task: task.trim() } : {}) };
      const s = await (machine ? suggestTeamOn(a, machine) : suggestTeam(a));
      const after = fit(s.roles, defaults ?? null);
      setRoles(after);
      setReport({ ...editReport(before, after, describe), by: "Assieme", undo: { roles: before, why, chosen, answers: was } });
      setWhy(s.why);
      touched();
      setChosen("");
    } catch (e) {
      setChangeError(fieldOf(e).message);
    } finally {
      setChanging(false);
    }
  };

  // Who can't start yet, and why: a coding agent not signed in waits at its sign-in; one that runs in a container
  // can't start without Docker Desktop, so it is left out of this start.
  const status = machine === null ? setup.status : null;
  const box = (r: RoleDraft) => (r.container ? docker[r.agent] : undefined);
  const noDocker = (r: RoleDraft) => { const b = box(r); return !!b && !(b.tool && b.running && b.image_ready); };
  const signedOut = (r: RoleDraft) => !!status?.agents[r.agent] && !status.agents[r.agent]!.signed_in;
  const waiting: Waiting[] = roles.flatMap((r) => noDocker(r)
    ? [{ name: r.name, why: !box(r)!.tool ? "needs Docker Desktop" : !box(r)!.running ? "needs Docker Desktop running" : "needs its container built" }]
    : signedOut(r) ? [{ name: r.name, why: `waits for ${kindName(r.agent)} sign-in` }] : []);
  const startable = startingRoles(roles, new Set(waiting.map((w) => w.name)));
  const startCount = startable.length;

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
      const brought = imported?.from === "bringover" ? {
        scripts: imported.scripts ?? {}, allow_scripts: imported.allow_scripts ?? [], cards: imported.cards ?? [],
        origin: { tool: imported.tool ?? "", label: imported.label ?? "" },
      } : {};
      const f = { ...form(), roles: startable.map(ownBrief), ...brought };
      const started = await (machine ? startTeamOn(f, machine) : startTeam(f));
      if (!kept) clearDraft(); // a kept draft the person didn't continue stays for next time
      onStarted?.(started.team);
      onClose();
    } catch (e) {
      const { field, message: m } = fieldOf(e);
      if (field === "project") { setFolderNote(m); setPage("task"); }
      else if (field.startsWith("role:")) setRoleErrors({ [roles.findIndex((x) => x.name === startable[Number(field.slice(5))]?.name)]: m });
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
      await folderSave(dirtyCopy.path);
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
      if (!still) setImported({ ...imported, running: null });
    } catch (e) {
      setStartError(errorText(e));
    }
  };

  const seats = assignMusicians(roles.map((r) => ({ kind: r.kind ?? guessKind(r.name), musician: r.musician })));
  const onStage: SeatOnStage[] = roles.map((r, i) => ({ role: r.name, instrument: seats[i].musician, blocked: waiting.some((w) => w.name === r.name) }));
  const scene: SetupScene = kept && asking ? { at: "kept", seats: kept.at === "task" ? [] : onStage }
    : leaving && page !== "task" ? { at: "discard", seats: onStage }
    : pending ? { at: "start", seats: onStage }
    : page === "task" ? { at: "task", later: !!last }
    : page === "other" ? (helping ? { at: "team", seats: [], reading: true } : { at: "team", seats: onStage })
    : { at: "team", seats: onStage, imported: !!imported?.running };
  const stage = <SetupStage scene={scene} />;
  const name = base(project);
  const asker = installed[0]?.[0] === "codex" ? "Codex" : "Claude Code";

  let body: React.ReactNode;
  if (offline) body = <SetupPage onCancel={onClose}><div className="setup-body"><Offline afterMs={0} /></div></SetupPage>;
  else if (page === "bring") body = (
    <BringOver onClose={() => setPage("task")} onImported={(d) => apply(d)} />
  );
  else if (page === "task") body = (
    <TaskStep first={!last} task={task} onTask={(t) => { setTask(t); touched(); }} project={project} stage={stage}
      canContinue={!!project && (folderMovesOn(check) || (!!check?.ok && !!check.uncommitted && !check.running_team && without))}
      chips={<ProjectStep machines={machines} machine={machine} project={project} recent={machine ? [] : recent}
        onMachine={(m) => {
          if (m === machine) return;
          latest.current++; // a check still running for the old machine can't land
          setMachine(m); setProject(""); setCheck(null); setCheckError(""); touched();
        }}
        onUse={(p) => { touched(); leaveLast(p); void use(p); }} onError={setFolderNote} onBringOver={() => setPage("bring")}
        onScript={() => void pickScript().then(async (p) => p && apply(await herdrImport(`script:${p}`)), (e) => setFolderNote(errorText(e)))} />}
      folder={project || folderNote || machineError ? { name, check, error: folderNote || machineError || checkError, setup: folder,
        onChoose: () => setFolderNote(""), onInstallTools: () => void installTools().catch((e) => setFolderNote(errorText(e))),
        onSaved: () => void verify(project, true), onContinueWithout: () => { setWithout(true); setPage("team"); }, onAddAgent } : null}
      onContinue={() => setPage("team")} onSkip={() => { setTask(""); setPage("team"); touched(); }}
      onBack={onBack} onCancel={cancel} />
  );
  else if (page === "rules" && practices) body = (
    <TeamRules practices={practices} value={practiceOn} onChange={(v) => { setPracticeOn(v); touched(); }} onDone={() => setPage("team")} />
  );
  else if (page === "other") body = (
    <HelpMeChoose presets={presets} last={lastIn(last, project)} project={project} task={task} machine={machine} agent={installed[0]?.[0] ?? "claude"}
      stage={stage} onHelping={setHelping} onPick={pick} onSuggested={suggested} onBack={() => setPage("team")} onCancel={cancel} />
  );
  else {
    const taskLine = (
      <p className="team-task">{task.trim() || "No task"}, in <code>{name}</code> on {machine ?? "This Mac"}.{"  "}
        <TextAction onClick={() => setPage("task")}>Edit task</TextAction>{"     "}
        <TextAction onClick={() => setPage("task")}>Change project</TextAction></p>
    );
    const side = practices && (
      <div className="team-side">{`Each agent gets the ${rulesOn(practices, practiceOn)} team rules and works in its own copy. `}
        <TextAction onClick={() => setPage("rules")}>See team rules</TextAction></div>
    );
    const blocked = !!imported?.running;
    const footer = <>
      <span className="setup-foot-note">{blocked
        ? `${planNote(roles, []).split(". ")[0]}. Once the team stops in ${imported!.tool ?? "herdr"}, you can start its ${agentsCount(roles.length)} here.`
        : planNote(roles, waiting)}</span>
      <span className="setup-foot-keys">
        <Key kind="outline" onClick={() => setPage("other")}>Other teams</Key>
        <Key kind="primary" disabled={blocked || !startCount || pending} onClick={() => void start()}>
          {pending ? "Starting…" : `Start ${agentsCount(blocked ? roles.length : startCount)}`}</Key>
      </span>
    </>;
    const docked = roles.find(noDocker);
    const reviewer = roles.findIndex((r) => (r.kind ?? guessKind(r.name)) === "reviewer");
    const foot = docked ? <span className="warn-inline">{!box(docked)!.tool ? <>{`Docker Desktop isn’t installed, so ${docked.name} can’t start yet. `}
          <TextAction onClick={() => void openLink(GET_DOCKER)}>Install Docker Desktop…</TextAction></>
        : !box(docked)!.running ? <>{`Docker Desktop isn’t running, so ${docked.name} can’t start yet. `}
          <TextAction onClick={() => void Promise.resolve(containerOpen()).catch((e) => setStartError(errorText(e)))}>Open Docker</TextAction></>
        : <>{`${docked.name}’s container isn’t built yet. The first time, it downloads about 1.5 GB. `}
          <TextAction onClick={() => void Promise.resolve(containerBuild(docked.agent)).catch((e) => setStartError(errorText(e)))}>Download and build</TextAction></>}</span>
      : roles.length >= 4 && practiceOn.steward !== true ? <>Teams of 4 or more run better with a steward: an extra agent that answers the others’ routine questions and passes decisions on to you.{" "}
          <TextAction onClick={() => { setPracticeOn({ ...practiceOn, steward: true }); touched(); }}>Add a steward ›</TextAction></>
      : reviewer >= 0 && have?.codex && roles.every((r) => r.agent !== "codex") ? <>A second coding agent catches different mistakes.{" "}
          <TextAction onClick={() => edit(reviewer, { agent: "codex" })}>Use Codex for the reviewer</TextAction></>
      : null;
    const notes = Object.fromEntries(roles.filter(signedOut).filter((r) => !noDocker(r)).map((r) => [r.name, (
      <div className="row-note warn" role="alert">
        <span>{`${kindName(r.agent)} isn’t signed in on this Mac, so ${r.name} can’t start yet.`}</span>
        <Key size="sm" onClick={() => setInstalling({ agent: r.agent, start: "signin" })}>Sign in</Key>
      </div>
    )]));
    body = (
      <SetupPage stage={stage} onBack={() => setPage("task")} onCancel={cancel} footer={footer}>
        <div className="team-body">
          {blocked ? (
            <div className="team-main">
              <div className="team-head">
                <h1><code>{imported!.label ?? name}</code>{` from ${imported!.tool ?? "herdr"}`}</h1>
                <p className="team-task">{task.trim() || "No task"}</p>
                <p className="team-why">{`${agentsCount(roles.length)} ${roles.length === 1 ? "is" : "are"} ready to bring over after you stop the team in ${imported!.tool ?? "herdr"}.`}</p>
              </div>
              <div className="team-roster">
                <span className="roster-band">{roles.map((r, i) => <Musician key={r.name} instrument={seats[i].musician} state="idle" role={r.name} scale={1} noDot />)}</span>
                <span>{teamSummary(roles)}</span>
              </div>
              <p className="warn-note" role="alert">{imported!.from === "herdr"
                ? `${imported!.running} is still running in herdr. Stop it there before you start the team. ` : `${imported!.running} `}
                <TextAction onClick={() => void checkAgain()}>Check again</TextAction></p>
              <div className="team-carries">
                <p><b>Carries over:</b>{` each agent keeps its name and works in its own copy.${task.trim() ? ` The task is “${task.trim()}”.` : ""}`}</p>
                {!!imported!.notes?.length && <p><b>Doesn’t carry over:</b>{` ${imported!.notes.map((n) => n.text).join(" ")}`}</p>}
              </div>
            </div>
          ) : (
            <div className={`team-main${report ? " changed" : ""}`}>
              <div className="team-head">
                <h1>{imported ? <><code>{imported.label ?? name}</code>{` from ${imported.tool ?? "herdr"}`}</> : teamTitle(roles)}</h1>
                {taskLine}
                {!report && (why || WHY[chosen]) && <p className="team-why">{`Why this team: ${lowerFirst(why || WHY[chosen])}`}</p>}
                {!report && <p className="team-hint">These settings work for most tasks. Click any setting to change it.</p>}
              </div>
              <EditAgents roles={roles} seats={seats} installed={have ?? {}} models={models} kinds={kinds} tools={tools} listKey={listKey}
                changed={report?.changed ?? []} notes={notes} roleErrors={roleErrors} foot={foot}
                onEdit={edit} onAdd={add} onMore={setMoreOf} onInstall={(k) => setInstalling({ agent: k, start: "install" })}
                onRules={setRulesOf} onToolPicker={setToolsOf} onDefaults={saveDefaults} />
              <div className="own-words">
                <input {...PLAIN_TEXT} aria-label="Change the team in your own words" value={words} disabled={changing}
                  placeholder="Change the team in your own words, for example “add a tester”"
                  onChange={(e) => setWords(e.target.value)} onKeyDown={(e) => e.key === "Enter" && (e.preventDefault(), void changeTeam())} />
                {changing ? <span className="own-words-hint">{`${editor?.[1] ?? asker} is changing the team…`}</span> : <>
                  <span className="own-words-hint">with</span>
                  {editors.length > 1
                    ? <MenuButton className="chip-button" width={200} ariaLabel={`Changes made by ${editor![1]}`} label={<span className="agent-chip">{editor![1]}<span className="caret">▾</span></span>}>
                        {editors.map(([id, label]) => <MenuItem key={id} checked={id === editor![0]} onSelect={() => pickEditor(id)}>{label}</MenuItem>)}
                      </MenuButton>
                    : <span className="own-words-hint">{editor?.[1] ?? asker}</span>}
                  <span className="own-words-hint">{"  Return ↵"}</span></>}
              </div>
              {report && <ChangeList by={report.by} changes={report.changes} onUndo={undoChange} />}
              {changeError && <p className="row-error" role="alert">{changeError}</p>}
              {!report && (
                <div className="team-questions">
                  <b>Or answer two questions, and Assieme adjusts the team</b>
                  <div className="team-question"><span>1. When to review</span>
                    <Segmented label="When to review" value={answers.review} disabled={changing}
                      options={REVIEW.map(([value, label]) => ({ value, label }))} onChange={(v) => void answer({ ...answers, review: v })} /></div>
                  <div className="team-question"><span>2. Priority</span>
                    <Segmented label="Priority" value={answers.priority} disabled={changing}
                      options={PRIORITY.map(([value, label]) => ({ value, label }))} onChange={(v) => void answer({ ...answers, priority: v })} /></div>
                </div>
              )}
              {startError && <div className="row-error" role="alert">{startError} <Details text={startDetail} /></div>}
              {dirtyCopy && (
                <div className="row-error-keys">
                  <Key size="sm" onClick={() => void saveDirtyCopy()}>Save them for review and start</Key>
                </div>
              )}
            </div>
          )}
          {side}
        </div>
      </SetupPage>
    );
  }

  return (
    <div ref={root} className="newteam-root">
      {body}
      {kept && asking && loaded && (
        <Sheet width={540} title={<>Continue setting up <code>{base(kept.project)}</code>?</>} onClose={() => setAsking(false)}
          actions={<><Key onClick={discardKept}>Discard and start over</Key><Key kind="primary" onClick={resume}>Continue</Key></>}>
          <p>{`You started a team here ${keptWhen(kept.savedAt)} and closed the window at ${kept.at === "task" ? "Task" : "Team and start"}.${kept.task ? ` Your answers are kept: “${kept.task}”.` : " Your answers are kept."}`}</p>
        </Sheet>
      )}
      {leaving && <KeepDraft name={name} onDiscard={() => { if (!kept) clearDraft(); onClose(); }} onStay={() => setLeaving(false)}
        replaces={kept ? base(kept.project) : null}
        onKeep={() => { saveDraft(snapshot()); onClose(); }} />}
      {moreOf !== null && roles[moreOf] && (
        <RoleMoreSheet role={roles[moreOf]} roles={roles} musician={seats[moreOf].musician} project={project}
          onEdit={(c) => edit(moreOf, c)} onBrief={() => setBriefOf(moreOf)} onClose={() => setMoreOf(null)} />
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
      {installing && <InstallSheet agent={installing.agent} start={installing.start} status={setup.status} machine={machine ?? undefined}
        onClose={() => setInstalling(null)} />}
    </div>
  );
}

/** 8b: leaving with Cancel or Escape keeps the answers as a draft unless the person discards them. A sheet hanging
 *  from the top bar. */
/** Paper 5c "What changed": under the own-words field, a row per change with what it was and what it is now. */
function ChangeList({ by, changes, onUndo }: { by: string; changes: TeamChange[]; onUndo: () => void }) {
  return (
    <section className="change-list" aria-label="What changed">
      <div className="change-head">
        <b>{changes.length ? `${by} made ${changes.length === 1 ? "1 change" : `${changes.length} changes`}` : "The team is the same"}</b>
        <Key size="sm" onClick={onUndo}>Undo</Key>
      </div>
      {changes.map((c, i) => (
        <div className="change-row" key={i}>
          <span className="change-tag"><span>{c.tag}</span></span>
          <div className="change-text">
            <span><code>{c.name}</code>{c.tag === "Changed" ? `’s ${c.what}` : `, ${c.what}`}</span>
            <span className="change-detail">
              {c.from && c.to ? <><s>{c.from}</s>{" → "}<span className="now">{c.to}</span></> : c.from ? <s>{c.from}</s> : c.to}
            </span>
          </div>
        </div>
      ))}
    </section>
  );
}

function KeepDraft({ name, replaces, onDiscard, onStay, onKeep }: { name: string; replaces: string | null; onDiscard: () => void; onStay: () => void; onKeep: () => void }) {
  const { ref, onKeyDown } = useModal(onStay, []);
  return (
    <div className="ui-scrim top-sheet-scrim">
      <div ref={ref} className="top-sheet" role="dialog" aria-modal="true" aria-labelledby="keep-draft-title" tabIndex={-1} onKeyDown={onKeyDown}>
        <h2 id="keep-draft-title" className="ui-sheet-title">Keep this team as a draft?</h2>
        <p className="ui-sheet-body">Assieme keeps your answers for <code>{name}</code>, so you can continue the next time you open it. Your project’s files stay as they are.
          {replaces && <> It replaces the draft kept for <code>{replaces}</code>.</>}</p>
        <div className="top-sheet-actions">
          <Key onClick={onDiscard}>Discard</Key>
          <span><TextAction className="soft" onClick={onStay}>Keep setting up</TextAction><Key kind="primary" onClick={onKeep}>Keep as draft</Key></span>
        </div>
      </div>
    </div>
  );
}
