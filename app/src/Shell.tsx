import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { activityUndo, getSettings, listTeams, notificationSettingsOpen, notificationsAsk, onNewTeam, onOpen, onOpenSettings, onPalette, pageReady, onStopAll, onStopTeam, reviewUndo, setSetting, teamBringBack, teamLeaveStopped, stopMenu, takeDraft, windowIsCurrent, windowNew, windowShows, type Clash, type CutOffTeam, type MergeResult, type FolderEntry, type Snapshot, type TaskDraft, type TeamDraft, type TeamListing, type UndoEdits } from "./bridge";
import { arrange, deleteFolder, dropAt, foldersOn, moveTo, nameError, newFolder, renameFolder, step, toggleFolder, trimName, type Ref, type Row, type TeamRow } from "./folders";
import { useMenuReorder } from "./useMenuReorder";
import { installedOf } from "./kinds";
import AddAgent from "./AddAgent";
import ConnectMachine from "./ConnectMachine";
import { Key, MenuButton, MenuDivider, MenuFolder, MenuHeading, MenuItem, MenuNameField, MenuNote, Notice, StatusMark, TextAction, withCode } from "./ui";
import { UpdateNotice, UpdatedNotice } from "./UpdateNotice";
import { UndoClashSheet, undoneText } from "./useMerge";
import { useUpdateState } from "./updates";
import mark16 from "./assets/topbar-16-ivory.png";
import mark32 from "./assets/topbar-32-ivory.png";
import NewTask from "./NewTask";
import FirstRun from "./FirstRun";
import { refreshFindings } from "./Findings";
import NewTeam from "./NewTeam";
import Settings from "./Settings";
import StopTeamSheet, { assiemeTeams, StopAllSheet } from "./StopTeamSheet";
import TeamBrief from "./TeamBrief";
import Window from "./Window";
import { tickStep } from "./GettingStarted";
import type { OpenLink } from "./useWindowSelection";
import "./Shell.css";
import { agentsCount, clock, errorText, plural } from "./format";
import { usePoll } from "./usePoll";
import { startOf } from "./start";

type Tab = "first-run" | "window";

/** The live team names, and the one to open on: most agents at a prompt, else the last listed, else a found team. */
export function liveTeams(snap: Snapshot | null): { names: string[]; neediest: string | null } {
  const rows = (snap?.teams ?? []).filter((t) => t.state === "live");
  const started = [...new Set(rows.map((t) => t.team))];
  const names = [...new Set([...started, ...(snap?.found_teams ?? []), ...(snap?.scheduled_teams ?? [])])];
  let neediest: string | null = started.length ? started[started.length - 1] : names[0] ?? null;
  let most = 0;
  for (const n of started) {
    const blocked = rows.filter((t) => t.team === n && t.status === "blocked").length;
    if (blocked > most) [most, neediest] = [blocked, n];
  }
  return { names, neediest };
}

const HERE = "This Mac";
/** Paper TopBar's 12 px chevron after the machine's name. */
const CHEVRON = (
  <svg className="chevron" width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
    <path d="M3 4.5 6 7.5l3-3" stroke="var(--color-text-mute)" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" />
  </svg>
);
/** "tomorrow, 14:32" from an ISO time: when Undo ends. */
export function untilText(iso: string, now = new Date()) {
  const t = new Date(iso);
  const days = Math.round((new Date(t).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86_400_000);
  const day = days === 0 ? "today" : days === 1 ? "tomorrow" : t.toLocaleDateString(undefined, { day: "numeric", month: "short" });
  return `${day}, ${clock(t)}`;
}

/** What the top bar's one notice slot shows, first that applies: another team needs you, a team stopped, an update is
 *  ready, Assieme was updated (plan, Review focus 4). */
export type Slot = { kind: "needs"; teams: { name: string; needs: number }[] } | { kind: "stopped"; cut: CutOffTeam }
  | { kind: "ready" } | { kind: "updated" } | null;
export function slotOf(needing: { name: string; needs: number }[], stopped: CutOffTeam[], ready: boolean, updated: boolean): Slot {
  if (needing.length) return { kind: "needs", teams: needing };
  if (stopped.length) return { kind: "stopped", cut: stopped[0] };
  if (ready) return { kind: "ready" };
  if (updated) return { kind: "updated" };
  return null;
}

const keyOf = (r: Row) => (r.kind === "folder" ? `folder:${r.name}` : `team:${r.team.name}`);
const inFolder = (r: Row) => (r.kind === "team" ? r.inFolder : null);
const refOfKey = (key: string): Ref => (key.startsWith("folder:") ? { folder: key.slice(7) } : { team: key.slice(5) });
/** "1 needs you", "2 need you"; nothing for 0. */
const needsYou = (n: number) => (n > 0 ? `${n} need${n === 1 ? "s" : ""} you` : undefined);

/** The This Mac menu's teams, grouped by machine (this Mac first), each with what its agents are doing. */
/** Each team as the service lists it: how many need the person, by its own rule (asking, stuck, paused by a fix or at a
 *  limit), and who asks a question. A team it doesn't list falls back to the terminals that show a prompt. */
export type Listed = Record<string, Pick<TeamListing, "need" | "asking">>;

export function teamsByMachine(snap: Snapshot | null, names: string[], listed: Listed = {}) {
  const rows = (snap?.teams ?? []).filter((t) => t.state === "live");
  const groups = new Map<string, { reachable: boolean; teams: { name: string; agents: number; needs: number; found: boolean }[] }>();
  for (const name of names) {
    const mine = rows.filter((t) => t.team === name);
    const machine = mine[0]?.machine ?? HERE;
    const g = groups.get(machine) ?? { reachable: true, teams: [] };
    if (mine.some((t) => t.reachable === false)) g.reachable = false;
    g.teams.push({ name, agents: mine.length, needs: listed[name]?.need ?? mine.filter((t) => t.status === "blocked").length,
      found: !mine.length && !!snap?.found_teams?.includes(name) });
    groups.set(machine, g);
  }
  return [...groups].sort(([a], [b]) => (a === HERE ? -1 : b === HERE ? 1 : a.localeCompare(b)));
}

/** The app's frame: the top bar with its team picker, the one window (list and panel), and First run until
 * "Open my team" is pressed. */
export default function Shell() {
  const [tab, setTab] = useState<Tab | null>(null);
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [listed, setListed] = useState<Listed>({});
  usePoll(async (live) => {
    try {
      const { teams } = await listTeams();
      if (live()) setListed(Object.fromEntries(teams.map((t) => [t.name, t])));
    } catch {
      // the next poll tries again
    }
  }, 5000, []);
  // A window opened on a team (`windows.rs`) starts on it; Shell moves on if that team has gone.
  const [picked, setPicked] = useState<string | null>(() => startOf(location.search).team);
  const [creating, setCreating] = useState(false);
  const [adding, setAdding] = useState(false);
  const [briefing, setBriefing] = useState(false);
  // The New task panel: the findings it is filled in from, none for an empty one, null while it is closed.
  const [tasking, setTasking] = useState<TaskDraft[] | null>(null);
  const [boardKey, setBoardKey] = useState(0);
  const [paletteKey, setPaletteKey] = useState(0);
  const [settings, setSettings] = useState(false);
  const [settingsAt, setSettingsAt] = useState<string | undefined>();
  const openDailyLimit = () => { setSettingsAt("general"); setSettings(true); };
  const [open, setOpen] = useState<OpenLink | null>(null);
  // A team just started in New team: shown as soon as it is live (until then the picked team would snap back).
  const [justStarted, setJustStarted] = useState<string | null>(null);
  const [awaiting, setAwaiting] = useState(false); // from a start until the next snapshot: "Opening …", not "No team is running"
  const onSnapshot = useCallback((s: Snapshot) => { setSnap(s); setAwaiting(false); }, []);
  const [merged, setMerged] = useState<(MergeResult & { team: string }) | null>(null);
  const [clash, setClash] = useState<{ team: string; role: string; clashes: Clash[] } | null>(null); // an undo that newer edits stopped
  const [undone, setUndone] = useState<{ role: string; nonce: number } | null>(null);
  const [discarded, setDiscarded] = useState<{ text: string; role: string; undo: string } | null>(null);
  const [notice, setNotice] = useState("");
  const [draft, setDraft] = useState<TeamDraft | null>(null);
  const [stopping, setStopping] = useState(false);
  const [stoppingAll, setStoppingAll] = useState<TeamListing[] | null>(null);
  const [connecting, setConnecting] = useState(false);
  const [startOn, setStartOn] = useState<string | null>(null); // "Start a team there": the machine New team opens on
  const leaveNewTeam = () => { setCreating(false); setDraft(null); setStartOn(null); };
  const update = useUpdateState();
  const [refocus, setRefocus] = useState<string | null>(null); // a row moved by Alt+arrow keeps focus
  useLayoutEffect(() => {
    if (!refocus) return;
    setRefocus(null);
    const row = [...document.querySelectorAll<HTMLElement>(".shell-bar [data-reorder]")].find((el) => el.dataset.reorder === refocus);
    row?.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
  }, [refocus]);
  // The This Mac menu's folders and order (the `folders` setting): read at start and each time the menu opens.
  const [saved, setSaved] = useState<FolderEntry[]>([]);
  const [naming, setNaming] = useState<string | null>(null); // the team whose New folder… field is open
  const [renaming, setRenaming] = useState<string | null>(null);
  const [fieldError, setFieldError] = useState<string | null>(null);
  const saving = useRef({ chain: Promise.resolve() as Promise<unknown>, pending: 0, read: false });
  const readFolders = () => getSettings().then((s) => {
    saving.current.read = true;
    if (!saving.current.pending) setSaved(s?.folders ?? []);
  }, () => {}); // a failed read keeps the last layout
  useEffect(() => { void readFolders(); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  /** Shows `next` at once; saves run one after another, and the last one's answer gives the layout. */
  const save = (next: FolderEntry[]) => {
    // Before one read has answered, a change would be built on no folders and write over the saved ones.
    if (!saving.current.read) {
      setNotice("Assieme couldn’t read your folders, so it kept them as they are. Try again in a moment.");
      return void readFolders();
    }
    if (JSON.stringify(next) === JSON.stringify(saved)) return;
    setSaved(next);
    const s = saving.current;
    s.pending++;
    s.chain = s.chain.then(() => setSetting("folders", next)).then(
      (answer) => { if (s.pending === 1) setSaved(answer?.folders ?? next); s.pending--; },
      (e) => { s.pending--; setNotice(errorText(e)); void readFolders(); },
    );
  };
  // First run's setup steps cover the window: its Settings strip behind them takes no Tab stop.
  const [firstRunCovered, setFirstRunCovered] = useState(false);
  // macOS asks about notifications at the first Open my team or Start, not at launch; refused, the window says so once.
  const [notifyOff, setNotifyOff] = useState(false);
  const asked = useRef(false);
  const askNotifications = () => {
    if (asked.current) return;
    asked.current = true;
    void notificationsAsk().then((ok) => setNotifyOff(!ok), () => {});
  };
  const startedTeam = (t: string) => { setJustStarted(t); setAwaiting(true); askNotifications(); };
  const { names, neediest } = liveTeams(snap);
  // A pick sticks while the service still lists the team's terminals: after a merge or a stop its finished agents
  // show "The team has stopped" there, instead of the window jumping to another team. It goes when the team does.
  // A team being started counts at once: waiting for its terminals showed the old team for seconds (L3).
  const startingTeams = (snap?.starting ?? []).filter((s) => !s.done).map((s) => s.team);
  const keep = !!picked && (names.includes(picked) || startingTeams.includes(picked) || (snap?.teams ?? []).some((t) => t.team === picked));
  const team = keep ? picked : neediest;
  const opening = !team && awaiting ? justStarted : null;
  const started = (snap?.teams ?? []).some((t) => t.team === team && t.state === "live");
  const row = (snap?.teams ?? []).find((t) => t.team === team); // a team on another machine says which (step 15)
  const away = row?.reachable === false;
  // Until the first snapshot answers, nothing decides: First run is what a new person should see.
  const shown: Tab = tab ?? (snap?.first_run_done ? "window" : "first-run");
  // Findings belong to their team: the panel filled in from them doesn't follow the window to another one.
  useEffect(() => setTasking((drafts) => (drafts?.length ? null : drafts)), [team]);

  useEffect(() => {
    const asked = onOpenSettings(() => { setSettingsAt(undefined); setSettings(true); });
    const newTeam = onNewTeam(() => { setSettings(false); setCreating(true); });
    const palette = onPalette(() => setPaletteKey((n) => n + 1));
    const stop = onOpen(({ team: t, role, view }) => {
      setPicked(t);
      setSettings(false);
      // The team switches; the window then selects the agent, or opens its review in the panel (Review Focus 5).
      setOpen({ team: t, role, view: view === "review" && role ? "review" : null, nonce: Date.now() });
      setTab("window");
    });
    void Promise.all([stop, asked, newTeam]).then(() => pageReady()).catch(() => {});
    return () => { void stop.then((off) => off()); void asked.then((off) => off()); void newTeam.then((off) => off()); void palette.then((off) => off()); };
  }, []);

  // The team shown stays put while another becomes neediest: switching under the person would move focus, and
  // typing, to another team's agent. It changes when they pick one or it stops.
  useEffect(() => {
    if (shown === "window" && team && !keep) setPicked(team);
  }, [shown, team, keep]);

  useEffect(() => {
    if (!justStarted || !(names.includes(justStarted) || startingTeams.includes(justStarted))) return;
    setPicked(justStarted);
    setOpen({ team: justStarted, role: null, view: null, nonce: Date.now() });
    setTab("window");
    setJustStarted(null);
  }, [justStarted, names, startingTeams.join("\n")]); // eslint-disable-line react-hooks/exhaustive-deps

  const openTeam = (t: string) => {
    setTab("window");
    startedTeam(t);
    void setSetting("first_run_done", true).catch(() => {}); // only a convenience: it asks again next time
  };

  // The window says which team it shows, from the first snapshot on: before it, `team` is null and would erase the
  // team this window was opened for.
  const answered = snap !== null;
  useEffect(() => {
    if (answered) void windowShows(team).catch(() => {});
  }, [answered, team]);

  // An assistant's draft opens in New team as soon as nothing is being filled in there, in the window used last only;
  // asked again at every snapshot while it waits.
  const waiting = snap?.draft ?? null;
  useEffect(() => {
    if (!waiting || creating) return;
    void windowIsCurrent().then(async (current) => {
      if (!current) return;
      const d = await takeDraft(waiting);
      if (!d) return;
      setSettings(false);
      setDraft(d);
      setCreating(true);
    }).catch(() => {}); // the next snapshot tries again
  }, [waiting, creating, snap]);

  // A draft whose team has started in its folder, from an assistant's session (or this window's own Start): New team
  // can't start another there, so it closes and the team shows. A start that failed leaves the draft to try again.
  const startedHere = creating && draft?.project
    ? (snap?.starting ?? []).find((s) => s.project === draft.project && !s.error)?.team ?? null
    : null;
  useEffect(() => {
    if (!startedHere) return;
    setCreating(false);
    setDraft(null);
    startedTeam(startedHere);
  }, [startedHere]); // eslint-disable-line react-hooks/exhaustive-deps

  const bringBack = async (role: string, of: string, run: () => Promise<UndoEdits>) => {
    try {
      const r = await run();
      if (r?.clashes?.length) return setClash({ team: of, role, clashes: r.clashes }); // the merge still stands
      setNotice(undoneText(role, r?.kept));
      setUndone((u) => ({ role, nonce: (u?.nonce ?? 0) + 1 }));
    } catch (e) {
      setNotice(errorText(e));
    }
  };
  const undo = (m: MergeResult & { team: string }) => {
    setMerged(null);
    void bringBack(m.role, m.team, () => reviewUndo(m.undo));
  };
  const undoDiscard = (d: { role: string; undo: string }) => {
    setDiscarded(null);
    void bringBack(d.role, team ?? "", () => activityUndo(d.undo));
  };

  const brief = () => { setBriefing(true); void tickStep("rules"); };
  const settingsButton = (
    <button type="button" className="bar-action" onClick={() => { setSettingsAt(undefined); setSettings(true); }}>Settings</button>
  );

  // A sheet or Settings covers the window: what's behind can't be reached by keyboard or VoiceOver either
  const covered = creating || adding || briefing || !!tasking || settings || stopping || !!stoppingAll || connecting;
  const agentsHere = (snap?.teams ?? []).filter((t) => t.team === team && t.state === "live").length;
  // Paper "stop the team (sheet)": whose question waits, and which teams on this Mac keep running.
  const asking = (team ? listed[team]?.asking : undefined) ?? (snap?.teams ?? []).filter((t) => t.team === team && t.status === "blocked" && t.role).map((t) => t.role!);
  const others = names.filter((n) => n !== team && !(snap?.teams ?? []).some((t) => t.team === n && t.machine));
  // Paper "another team needs you" and "Team cut off": the notice slot after the switcher. A team cut off while another
  // runs is offered there; with no team running the panel offers it in full.
  const needing = teamsByMachine(snap, names, listed).flatMap(([, g]) => g.teams).filter((t) => t.name !== team && t.needs > 0);
  const cutOff = snap?.cut_off ?? [];
  const stoppedTeams = team ? cutOff.filter((t) => !t.live) : [];
  const slot = slotOf(needing, stoppedTeams, update?.state === "ready" && !!update.version, !!update?.updated);
  const canStop = shown === "window" && started && !away && !covered;
  const canStopAll = !covered && (snap?.teams ?? []).some((t) => t.state === "live" && !t.machine);
  useEffect(() => { void stopMenu(canStop, canStopAll).catch(() => {}); }, [canStop, canStopAll]);
  const askStopAll = async () => {
    try {
      const { teams } = await listTeams();
      if (assiemeTeams(teams).here.length) setStoppingAll(teams);
      else setNotice("No team is running on this Mac.");
    } catch (e) {
      setNotice(errorText(e));
    }
  };
  // The File menu's items: greyed out while they can't be used, but a press can be under way as that changes.
  const menu = useRef({ one: () => {}, all: () => {} });
  menu.current = { one: () => { if (canStop) setStopping(true); }, all: () => { if (canStopAll) void askStopAll(); } };
  useEffect(() => {
    const offs = [onStopTeam(() => menu.current.one()), onStopAll(() => menu.current.all())];
    return () => offs.forEach((off) => void off.then((f) => f()));
  }, []);
  const openWindow = (t: string) => void windowNew(t).catch((e) => setNotice(errorText(e)));
  const machines = teamsByMachine(snap, names, listed);
  const all = machines.flatMap(([, g]) => g.teams.map((t) => t.name));
  const fieldOk = (error: string | null) => (setFieldError(error), !error);
  const folderRow = (r: Extract<Row, { kind: "folder" }>) => renaming === r.name
    ? <MenuNameField initial={r.name} error={fieldError} onChange={() => setFieldError(null)} onCancel={() => setRenaming(null)}
      onSave={(n) => fieldOk(nameError(saved, n, r.name)) && (save(renameFolder(saved, r.name, trimName(n))), setRenaming(null), true)} />
    : <MenuFolder name={r.name} open={r.open} onToggle={() => save(toggleFolder(saved, r.name))}
      hint={r.open ? undefined : plural(r.teams.length, "team")} needs={r.open ? undefined : needsYou(r.needs)}
      rowMenu={<>
        <MenuHeading>{r.name}</MenuHeading>
        <MenuItem keepOpen onSelect={() => { setFieldError(null); setRenaming(r.name); }}>Rename folder…</MenuItem>
        <MenuItem onSelect={() => save(deleteFolder(saved, r.name))}>Delete folder</MenuItem>
      </>} />;
  // Reordering: drag a row, or Alt+ArrowUp / Alt+ArrowDown on it; focus stays on the row that moved.
  const { drag, target, props: reorder } = useMenuReorder((dragged, t) => save(dropAt(saved, all, dragged, t)));
  // the dragged row, and an open folder's teams with it
  const lifted = (r: Row) => !!drag && (drag.key === keyOf(r) || drag.key === `folder:${inFolder(r)}`);
  const rowClass = (r: Row, machine: string) => {
    const k = keyOf(r), here = drag?.machine === machine;
    return ["reorder-row", lifted(r) && "dragging", here && target?.line === k && "drop-before", here && target?.after === k && "drop-after",
      here && r.kind === "folder" && target?.into === r.name && "drop-into"].filter(Boolean).join(" ");
  };
  const altArrow = (e: React.KeyboardEvent) => {
    const el = e.target as HTMLElement, row = el.closest<HTMLElement>("[data-reorder]");
    if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown") || !row || el.closest("[data-popover]")) return;
    e.preventDefault();
    e.stopPropagation();
    const g = machines.find(([m]) => m === row.closest<HTMLElement>("[data-machine]")?.dataset.machine)?.[1];
    const key = row.dataset.reorder!;
    const next = g && step(saved, all, arrange(g.teams, saved), refOfKey(key), e.key === "ArrowUp" ? -1 : 1);
    if (next) {
      save(next);
      setRefocus(key);
    }
  };
  const teamRow = (t: TeamRow, inFolder: string | null, mates: TeamRow[]) => {
    const folders = foldersOn(mates, saved);
    return (
      <MenuItem key={`team:${t.name}`} mono indent={!!inFolder} checked={t.name === team} onSelect={() => setPicked(t.name)}
        second={{ label: "Open in new window", spoken: `Open ${t.name} in new window`, onSelect: () => openWindow(t.name) }}
        hint={t.found ? "Outside Assieme" : t.agents ? agentsCount(t.agents) : "Stopped"} needs={t.agents ? needsYou(t.needs) : undefined}
        rowMenu={<>
          <MenuHeading>{t.name}</MenuHeading>
          <MenuItem onSelect={() => openWindow(t.name)}>Open in new window</MenuItem>
          <MenuItem keepOpen submenu={<>
            {folders.map((f) => <MenuItem key={f} checked={f === inFolder} onSelect={() => save(moveTo(saved, all, t.name, f))}>{f}</MenuItem>)}
            {folders.length > 0 && <MenuDivider />}
            {naming === t.name
              ? <MenuNameField error={fieldError} onChange={() => setFieldError(null)} onCancel={() => setNaming(null)}
                onSave={(n) => {
                  // a folder of that name with no team on this machine is not listed here: the team joins it
                  const hidden = saved.find((e) => "folder" in e && !folders.includes(e.folder) && e.folder.toLowerCase() === trimName(n).toLowerCase());
                  if (!hidden && !fieldOk(nameError(saved, n))) return false;
                  save(hidden && "folder" in hidden ? moveTo(saved, all, t.name, hidden.folder) : newFolder(saved, all, t.name, trimName(n)));
                  setNaming(null);
                  if (saving.current.read) void tickStep("folders"); // a team sorted into a folder
                  return true;
                }} />
              : <MenuItem keepOpen onSelect={() => { setFieldError(null); setNaming(t.name); }}>New folder…</MenuItem>}
          </>}>Move to folder</MenuItem>
          {inFolder && <><MenuDivider /><MenuItem onSelect={() => save(moveTo(saved, all, t.name, null))}>Remove from folder</MenuItem></>}
        </>}>
        {t.name}
      </MenuItem>
    );
  };
  // The This Mac menu: from the switcher, and from the notice slot when another team needs you.
  const thisMac = <>
            <div {...reorder} onKeyDown={altArrow}>
              {machines.map(([machine, g], i) => (
                <div key={machine} role="group" aria-label={`On ${machine}`} data-machine={machine}>
                  {i > 0 && <MenuDivider />}
                  <MenuHeading aside={machine === HERE ? "Ready now" : g.reachable ? <span className="ok">Connected</span> : "Can’t be reached"}>On {machine}</MenuHeading>
                  {arrange(g.teams, saved).map((r) => (
                    <div key={keyOf(r)} data-reorder={keyOf(r)} data-in={inFolder(r) ?? undefined} className={rowClass(r, machine)}
                      style={lifted(r) ? { transform: "translate(6px, -8px)" } : undefined}>
                      {r.kind === "folder" ? folderRow(r) : teamRow(r.team, r.inFolder, g.teams)}
                    </div>
                  ))}
                  {machine !== HERE && <MenuNote>Keeps working while this Mac sleeps</MenuNote>}
                </div>
              ))}
            </div>
            {names.length > 0 && <MenuDivider />}
            <MenuItem hint="⌘N" onSelect={() => setCreating(true)}>New team…</MenuItem>
            <MenuItem onSelect={() => setConnecting(true)}>Connect a machine…</MenuItem>
            {started && !away && <><MenuDivider /><MenuItem onSelect={() => setStopping(true)}>Stop {team}…</MenuItem></>}
  </>;
  return (
    <div className="shell">
      {shown !== "first-run" && (
        <div className="shell-bar" data-tauri-drag-region inert={covered}>
          {/* Paper "agent selected (A)" top bar: the team switcher opens the This Mac menu. */}
          <MenuButton className="team-switch" width={360} onOpen={() => { setNaming(null); setRenaming(null); void readFolders(); }} ariaLabel={team ?? opening ? `Team: ${team ?? opening}, ${row?.machine ?? HERE}` : `No team running, ${HERE}`} label={<>
            <img className="brand" src={mark16} srcSet={`${mark32} 2x`} width="16" height="16" alt="" />
            <span className="team-name">{team ?? opening ?? "No team running"}</span>
            <span className="where">{row?.machine ?? HERE}</span>{CHEVRON}
          </>}>
            {thisMac}
          </MenuButton>
          {slot?.kind === "needs" && (
            <MenuButton className="slot-pill needs" width={360} onOpen={() => { setNaming(null); setRenaming(null); void readFolders(); }} label={<>
              <StatusMark state="needs" />
              <span>{slot.teams.length === 1 ? <>{slot.teams[0].name} needs you · {slot.teams[0].needs}</>
                : <>{slot.teams.length} teams need you · {slot.teams.reduce((n, t) => n + t.needs, 0)}</>}</span>{CHEVRON}
            </>}>
              {thisMac}
            </MenuButton>
          )}
          {slot?.kind === "stopped" && <StoppedPill cut={slot.cut} onBack={startedTeam} onNote={setNotice} />}
          {slot?.kind === "ready" && <UpdateNotice />}
          {slot?.kind === "updated" && <UpdatedNotice />}
          <div className="shell-grow" data-tauri-drag-region />
          <div className="shell-actions">
            {started && <button type="button" className="bar-action" disabled={away} onClick={brief}>Team brief</button>}
            {started && <Key size="sm" disabled={away} onClick={() => setAdding(true)}>+ Add agent</Key>}
            {settingsButton}
          </div>
        </div>
      )}
      {shown === "first-run" && !firstRunCovered && <div className="window-strip" data-tauri-drag-region inert={covered}>{settingsButton}</div>}
      {/* First run stays mounted so its snapshot poll keeps the team list fresh. */}
      <div className="shell-page" hidden={shown !== "first-run"} inert={covered}>
        <FirstRun pollMs={5000} justStarted={justStarted} onSnapshot={onSnapshot} onOpenTeam={openTeam} onLeave={() => setTab("window")} shown={shown === "first-run"} onCovering={setFirstRunCovered}
          onDailyLimit={openDailyLimit} settingsOpen={settings} />
      </div>
      {shown === "window" && (
        <div className="shell-page" inert={covered}>
          <Window team={team} opening={opening} cutOff={team ? cutOff.filter((t) => t.live) : cutOff} onCutOffStarted={startedTeam} starting={snap?.starting ?? []} open={open} boardKey={boardKey} paletteKey={paletteKey}
            onNewTeam={() => setCreating(true)} onNewTask={() => setTasking([])} onAddTasks={setTasking}
            onOtherApps={() => { setSettingsAt("apps"); setSettings(true); }}
            onMerged={(m) => { setNotice(""); setMerged({ ...m, team: team ?? "" }); void tickStep("review"); }} onDiscarded={(text, r) => { setNotice(""); setDiscarded(r?.undo ? { text, role: r.role, undo: r.undo } : null); if (!r?.undo) setNotice(text); }} undone={undone}
            onOpenFixes={() => { setSettingsAt("fixes"); setSettings(true); }}
            onSettings={() => { setSettingsAt(undefined); setSettings(true); }}
            onHelp={() => setSettings(false)}
            onAddAgent={started && !away ? () => setAdding(true) : undefined}
            onStopTeam={canStop ? () => setStopping(true) : undefined}
            onTeamBrief={started && !away ? brief : undefined}
            onFolders={() => document.querySelector<HTMLElement>(".team-switch")?.click()} />
        </div>
      )}
      {merged && (
        <Notice key={merged.undo} ms={10_000} onDone={() => setMerged(null)}
          action={<TextAction size="sm" onClick={() => undo(merged)}>Undo</TextAction>}>
          {merged.committed?.length ? "Committed your edits and merged" : "Merged"} <code>{merged.role}</code> into <code>{merged.base}</code>.{merged.problem && <> {merged.problem}</>}
          {merged.committed?.length ? " Undo reverses both." : merged.undo_until ? ` Undo stays in Activity until ${untilText(merged.undo_until)}.` : " Undo stays in Activity."}
        </Notice>
      )}
      {discarded && (
        <Notice key={discarded.undo} ms={10_000} onDone={() => setDiscarded(null)}
          action={<TextAction size="sm" onClick={() => undoDiscard(discarded)}>Undo</TextAction>}>{discarded.text}</Notice>
      )}
      {notifyOff && (
        <Notice ms={30_000} onDone={() => setNotifyOff(false)}
          action={<TextAction size="sm" onClick={() => void notificationSettingsOpen()}>Open notification settings</TextAction>}>
          Notifications are off, so Assieme can’t tell you when an agent needs you.
        </Notice>
      )}
      {notice && <Notice key={notice} ms={8000} onDone={() => setNotice("")}>{withCode(notice)}</Notice>}
      {clash && <UndoClashSheet {...clash} onClose={() => setClash(null)} />}
      {creating && (
        <div inert={settings}>
          <NewTeam key={draft?.id ?? "new"} clis={installedOf(snap?.clis)} draft={draft} on={startOn} limits={snap?.limits} onDailyLimit={openDailyLimit} settingsOpen={settings}
            onClose={leaveNewTeam} onStarted={startedTeam}
            onAddAgent={(t) => { leaveNewTeam(); setPicked(t); setTab("window"); setAdding(true); }} />
        </div>
      )}
      {adding && team && (
        <AddAgent team={team} roles={(snap?.teams ?? []).filter((t) => t.team === team && t.state === "live").map((t) => t.role ?? t.address)}
          clis={installedOf(snap?.clis)} onClose={() => setAdding(false)} />
      )}
      {briefing && team && <TeamBrief team={team} onClose={() => setBriefing(false)} />}
      {tasking && team && (
        <NewTask team={team} drafts={tasking} onAddAgent={() => { setTasking(null); setAdding(true); }}
          onClose={(added, note) => {
            setTasking(null);
            if (added) { setBoardKey((k) => k + 1); refreshFindings(); void tickStep("board"); }
            if (note) setNotice(note);
          }} />
      )}
      {stopping && team && (
        <StopTeamSheet team={team} agents={agentsHere} asking={asking} others={others} onClose={() => setStopping(false)} />
      )}
      {stoppingAll && <StopAllSheet teams={stoppingAll} onClose={() => setStoppingAll(null)} />}
      {connecting && createPortal(
        <ConnectMachine onClose={() => setConnecting(false)} onUse={(m) => { setConnecting(false); setStartOn(m); setCreating(true); }} />, document.body,
      )}
      {settings && (
        <Settings team={team} section={settingsAt} onClose={() => setSettings(false)}
          onOpenTeam={(t, role) => {
            setSettings(false);
            setPicked(t);
            setOpen({ team: t, role, view: role ? "review" : null, nonce: Date.now() });
            setTab("window");
          }} />
      )}
    </div>
  );
}

/** Paper "Team cut off" with another team running: "docs-site stopped ⌄" in the notice slot, its menu offering it back. */
function StoppedPill({ cut, onBack, onNote }: { cut: CutOffTeam; onBack: (team: string) => void; onNote: (text: string) => void }) {
  const n = cut.agents.length;
  const run = (call: () => Promise<unknown>, done?: () => void) => void call().then(done, (e) => onNote(errorText(e)));
  return (
    <MenuButton className="slot-pill" label={<><span><code>{cut.team}</code> stopped</span>{CHEVRON}</>}>
      <MenuItem strong detail={n === 1 ? "1 agent goes back to its conversation, with its changes." : `${n} agents go back to their conversations, with their changes.`}
        onSelect={() => run(() => teamBringBack(cut.team), () => onBack(cut.team))}>Bring the team back</MenuItem>
      <MenuItem onSelect={() => run(() => teamLeaveStopped(cut.team))}>Leave it stopped</MenuItem>
    </MenuButton>
  );
}
