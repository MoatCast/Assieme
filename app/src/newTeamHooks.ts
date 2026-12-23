// The state New team holds, by what it is about: the options the brain offers, the project's folder, the team changed
// in the person's own words, and the containers its agents need.
import { useEffect, useRef, useState } from "react";
import {
  checkProject, containerBuild, containerStatus, draftEdit, fieldOf, getSettings, suggestTeam, teamPresets, terminalState,
  type AgentKind, type ContainerState, type KindInfo, type ModelOptions, type PermissionTable, type Practices, type Preset,
  type ProjectCheck, type RoleDraft, type Settings, type TeamForm,
} from "./bridge";
import { errorText } from "./format";
import { editReport, type Describe, type TeamChange } from "./newTeamSteps";
import { checkProjectOn, suggestTeamOn } from "./remote";
import { usePoll } from "./usePoll";

/** The last team started, with the folder it worked in and its task. */
type LastTeam = Preset & { project?: string; task?: string };
type Presets = Awaited<ReturnType<typeof teamPresets>>;

/** What the brain offers a new team, and Settings › Defaults for new teams. Asked until the service answers; `onLoaded`
 *  then fills the form, once. */
export function useNewTeamOptions(retryMs: number, onLoaded: (p: Presets, s: Settings | null) => void) {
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

  usePoll(async (live) => {
    let p: Presets, s: Settings | null;
    try {
      [p, s] = await Promise.all([teamPresets(), Promise.resolve(getSettings()).catch(() => null)]);
    } catch {
      if (live()) setOffline(true);
      return;
    }
    if (!live()) return;
    setOffline(false);
    setPresets(p.presets);
    setLast(p.last);
    setRecent(p.recent ?? []);
    setPractices(p.practices);
    setModels(p.models);
    setKinds(p.kinds ?? {});
    setPerms(p.permissions ?? null);
    setDefaults(s?.defaults);
    onLoaded(p, s);
    setLoaded(true);
    return false;
  }, retryMs, []);

  return { offline, presets, last, recent, loaded, practices, models, kinds, perms, defaults, setDefaults };
}

/** The team's folder, on this Mac or another machine, and what the check of it says. */
export function useProjectCheck(recheckMs: number) {
  const [machine, showMachine] = useState<string | null>(null); // null: this Mac
  const on = useRef<string | null>(null); // the machine as of now: a kept draft sets it and checks its folder in one go
  const setMachine = (m: string | null) => { on.current = m; showMachine(m); };
  const [project, setProject] = useState("");
  const [check, setCheck] = useState<ProjectCheck | null>(null);
  const [checkError, setCheckError] = useState("");
  const [without, setWithout] = useState(false); // Continue without the unsaved files
  const [folderNote, setFolderNote] = useState("");
  const latest = useRef(0); // only the newest folder check may change what is shown

  /** keep: leave the shown result in place until the new one arrives (after a save). */
  const verify = async (p: string, keep = false): Promise<ProjectCheck | null> => {
    const id = ++latest.current;
    setCheckError("");
    if (!keep) setCheck(null);
    try {
      const c = await (on.current ? checkProjectOn(p, on.current) : checkProject(p));
      if (id !== latest.current) return null;
      setCheck(c);
      return c;
    } catch (e) {
      if (id === latest.current) setCheckError(errorText(e));
      return null;
    }
  };
  /** A folder chosen: checked. */
  const choose = (p: string) => {
    setProject(p);
    setWithout(false);
    setFolderNote("");
    return verify(p);
  };
  /** Another machine: its folder is chosen anew. */
  const changeMachine = (m: string | null) => {
    latest.current++; // a check still running for the old machine can't land
    setMachine(m);
    setProject("");
    setCheck(null);
    setCheckError("");
  };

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

  return { machine, setMachine, changeMachine, project, check, checkError, without, setWithout, folderNote, setFolderNote, verify, choose };
}

/** Which agent changes a team in your own words, when both are installed: the one picked last. */
const EDITOR_KEY = "assieme.team-editor";
type Answers = { review: string; priority: string };

/** The team changed in the person's own words or by the two questions, with what changed and Undo. `team` is the team on
 *  screen; `replace` puts another in its place. */
export function useDraftEdit({ team, replace, form, machine, installed, fit, defaults, describe, touched }: {
  team: { roles: RoleDraft[]; why: string; chosen: string };
  replace: (t: { roles: RoleDraft[]; why: string; chosen: string }) => void;
  form: () => TeamForm; machine: string | null; installed: (readonly [AgentKind, string])[];
  fit: (roles: RoleDraft[], d?: Settings["defaults"] | null) => RoleDraft[]; defaults: Settings["defaults"];
  describe: Describe; touched: () => void;
}) {
  const [words, setWords] = useState("");
  const [changing, setChanging] = useState(false);
  const [changeError, setChangeError] = useState("");
  const [report, setReport] = useState<{ changes: TeamChange[]; changed: string[]; by: string; undo: typeof team & { answers: Answers } } | null>(null);
  const [answers, setAnswers] = useState<Answers>({ review: "", priority: "" });
  const [editorPick, setEditorPick] = useState(() => localStorage.getItem(EDITOR_KEY));
  // Who changes the team in your own words: Claude Code or Codex, the one you picked last when both are installed.
  const editors = installed.filter(([id]) => id === "claude" || id === "codex");
  const editor = editors.find(([id]) => id === editorPick) ?? editors[0];
  const pickEditor = (id: string) => { localStorage.setItem(EDITOR_KEY, id); setEditorPick(id); };
  const now = useRef(team); // the team as the answer arrives: an improved brief can land while it is on its way
  now.current = team;
  const asked = useRef(0); // only the newest change may land
  /** Another team takes this one's place: the last change's report goes, and one still on its way is dropped. */
  const reset = () => { asked.current++; setChanging(false); setReport(null); };
  const undoChange = () => { if (!report) return; const { answers: a, ...was } = report.undo; replace(was); setAnswers(a); setReport(null); };

  /** Runs one change of the team: what comes back replaces it, and the card says what changed. */
  const change = async (by: string, ask: () => Promise<{ roles: RoleDraft[]; why: string }>) => {
    const id = ++asked.current;
    setChanging(true);
    setChangeError("");
    try {
      const { roles, why } = await ask();
      if (id !== asked.current) return;
      setReport({ ...editReport(now.current.roles, roles, describe), by, undo: { ...now.current, answers } });
      replace({ roles, why, chosen: "" });
      touched();
    } catch (e) {
      if (id === asked.current) setChangeError(fieldOf(e).message);
    } finally {
      if (id === asked.current) setChanging(false);
    }
  };
  /** 5c: the team changed in the person's own words; the card says what changed, with Undo. */
  const changeTeam = async () => {
    if (!words.trim() || changing) return;
    await change(editor?.[1] ?? "Assieme", async () => {
      const d = await draftEdit(form(), words.trim(), editor?.[0]);
      // A new agent starts from Settings › Defaults for new teams; an agent already here keeps what the words left it.
      const roles = d.roles.map((x) => fit([x], team.roles.some((o) => o.name === x.name) ? null : defaults ?? null)[0]);
      return { roles, why: d.why || team.why };
    });
  };
  /** 5c's two questions: each answer asks for a team that fits, as Help me choose does. */
  const answer = async (next: Answers) => {
    setAnswers(next);
    await change("Assieme", async () => {
      const { project, task } = form();
      const a = { project, size: task ? "" : "feature", review: next.review === "end" ? "end" : "every",
        budget: next.priority === "fast" ? "fast" : "lean", ...(task ? { task } : {}) };
      const s = await (machine ? suggestTeamOn(a, machine) : suggestTeam(a));
      return { roles: fit(s.roles, defaults ?? null), why: s.why };
    });
  };

  return { words, setWords, changing, changeError, report, reset, undoChange, changeTeam, answers, answer,
    editors, editor, pickEditor };
}

/** Containers need Docker Desktop running and the container built: asked again every few seconds while `on`. `builds`:
 *  each Download and build under way, by its terminal, or why the last one failed. */
export function useContainers(roles: RoleDraft[], on: boolean, recheckMs: number) {
  const [docker, setDocker] = useState<Partial<Record<AgentKind, ContainerState>>>({});
  const boxed = [...new Set(roles.filter((r) => r.container).map((r) => r.agent))].join(",");
  const [builds, setBuilds] = useState<Partial<Record<AgentKind, { address?: string; error?: string }>>>({});
  usePoll(async (live) => {
    await Promise.all((boxed.split(",") as AgentKind[]).map(async (k) => {
      const address = builds[k]?.address;
      // the terminal first: a build that ends between the two answers must not read as failed
      const ended = !!address && (await terminalState(address).catch(() => "running")) === "finished";
      const st = await containerStatus(k);
      if (!live() || !st) return;
      setDocker((d) => ({ ...d, [k]: st }));
      if (address && (ended || st.image_ready))
        setBuilds((b) => ({ ...b, [k]: st.image_ready ? undefined : { error: "The build didn’t finish. Its terminal shows why; try again." } }));
    }));
  }, recheckMs, [boxed, builds], !!boxed && on);
  const build = async (k: AgentKind) => {
    try {
      const { address } = await containerBuild(k);
      setBuilds((b) => ({ ...b, [k]: { address } }));
    } catch (e) {
      setBuilds((b) => ({ ...b, [k]: { error: errorText(e) } }));
    }
  };
  return { docker, builds, build };
}
