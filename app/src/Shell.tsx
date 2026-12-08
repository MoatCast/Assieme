import { Fragment, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { listTeams, notificationSettingsOpen, notificationsAsk, onNewTeam, onOpen, onOpenSettings, onPalette, reviewUndo, setSetting, stopTeam, takeDraft, type MergeResult, type Snapshot, type TeamDraft } from "./bridge";
import { installedOf } from "./kinds";
import AddAgent from "./AddAgent";
import ConnectMachine from "./ConnectMachine";
import { setMusicianMode, useMusicianMode, type MusicianMode } from "./musicianMode";
import { Key, MenuButton, MenuDivider, MenuHeading, MenuItem, MenuNote, Sheet } from "./ui";
import mark16 from "./assets/topbar-16-ivory.png";
import mark32 from "./assets/topbar-32-ivory.png";
import BringOver from "./BringOver";
import { NewTask } from "./Board";
import FirstRun from "./FirstRun";
import NewTeam from "./NewTeam";
import { Notice } from "./Review";
import Settings from "./Settings";
import TeamBrief from "./TeamBrief";
import Window, { type OpenLink } from "./Window";
import "./Shell.css";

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

/** The This Mac menu's teams, grouped by machine (this Mac first), each with what its agents are doing. */
/** Who needs the person in each team, by the service's own rule (asking, stuck, paused by a fix); a team it doesn't
 *  list falls back to the terminals that show a prompt. */
export type Asking = Record<string, string[]>;

export function teamsByMachine(snap: Snapshot | null, names: string[], asking: Asking = {}) {
  const rows = (snap?.teams ?? []).filter((t) => t.state === "live");
  const groups = new Map<string, { reachable: boolean; teams: { name: string; agents: number; needs: number; found: boolean }[] }>();
  for (const name of names) {
    const mine = rows.filter((t) => t.team === name);
    const machine = mine[0]?.machine ?? HERE;
    const g = groups.get(machine) ?? { reachable: true, teams: [] };
    if (mine.some((t) => t.reachable === false)) g.reachable = false;
    g.teams.push({ name, agents: mine.length, needs: asking[name]?.length ?? mine.filter((t) => t.status === "blocked").length,
      found: !mine.length && !!snap?.found_teams?.includes(name) });
    groups.set(machine, g);
  }
  return [...groups].sort(([a], [b]) => (a === HERE ? -1 : b === HERE ? 1 : a.localeCompare(b)));
}

const agents = (n: number) => `${n} agent${n === 1 ? "" : "s"}`;
/** "a", "a and b", "a, b and c" with each name as its own node. */
const list = (items: ReactNode[]) => items.map((n, i) => <Fragment key={i}>{i > 0 && (i === items.length - 1 ? " and " : ", ")}{n}</Fragment>);

/** The app's frame: the top bar with its team picker, the one window (list and panel), and First run until
 * "Open my team" is pressed. */
export default function Shell() {
  const [tab, setTab] = useState<Tab | null>(null);
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [askingByTeam, setAskingByTeam] = useState<Asking>({});
  useEffect(() => {
    let stopped = false;
    const poll = () => listTeams()
      .then(({ teams }) => !stopped && setAskingByTeam(Object.fromEntries(teams.filter((t) => t.asking).map((t) => [t.name, t.asking!]))))
      .catch(() => {}); // the next poll tries again
    void poll();
    const timer = setInterval(poll, 5000);
    return () => { stopped = true; clearInterval(timer); };
  }, []);
  const [picked, setPicked] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [bringing, setBringing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [briefing, setBriefing] = useState(false);
  const [tasking, setTasking] = useState(false);
  const [boardKey, setBoardKey] = useState(0);
  const [paletteKey, setPaletteKey] = useState(0);
  const [settings, setSettings] = useState(false);
  const [settingsAt, setSettingsAt] = useState<string | undefined>();
  const [open, setOpen] = useState<OpenLink | null>(null);
  // A team just started in New team: shown as soon as it is live (until then the picked team would snap back).
  const [justStarted, setJustStarted] = useState<string | null>(null);
  const [merged, setMerged] = useState<MergeResult | null>(null);
  const [notice, setNotice] = useState("");
  const [draft, setDraft] = useState<TeamDraft | null>(null);
  const [stopping, setStopping] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const musicians = useMusicianMode();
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
  const { names, neediest } = liveTeams(snap);
  // A pick sticks while the service still lists the team's terminals: after a merge or a stop its finished agents
  // show "The team has stopped" there, instead of the window jumping to another team. It goes when the team does.
  // A team being started counts at once: waiting for its terminals showed the old team for seconds (L3).
  const startingTeams = (snap?.starting ?? []).filter((s) => !s.done).map((s) => s.team);
  const keep = !!picked && (names.includes(picked) || startingTeams.includes(picked) || (snap?.teams ?? []).some((t) => t.team === picked));
  const team = keep ? picked : neediest;
  const started = (snap?.teams ?? []).some((t) => t.team === team && t.state === "live");
  const row = (snap?.teams ?? []).find((t) => t.team === team); // a team on another machine says which (step 15)
  const away = row?.reachable === false;
  // Until the first snapshot answers, nothing decides: First run is what a new person should see.
  const shown: Tab = tab ?? (snap?.first_run_done ? "window" : "first-run");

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

  const openTeam = () => {
    setTab("window");
    askNotifications();
    void setSetting("first_run_done", true).catch(() => {}); // only a convenience: it asks again next time
  };

  // An assistant's draft opens in New team as soon as nothing is being filled in there.
  const waiting = snap?.draft ?? null;
  useEffect(() => {
    if (!waiting || creating) return;
    void takeDraft(waiting).then((d) => {
      if (!d) return;
      setSettings(false);
      setDraft(d);
      setCreating(true);
    }).catch(() => {}); // the next snapshot tries again
  }, [waiting, creating]);

  const undo = async (m: MergeResult) => {
    setMerged(null);
    try {
      await reviewUndo(m.undo);
      setNotice(`Undone. ${m.role}'s work is back, ready to review.`);
    } catch (e) {
      setNotice(e instanceof Error ? e.message : String(e));
    }
  };

  const settingsButton = (
    <button type="button" className="bar-action" onClick={() => { setSettingsAt(undefined); setSettings(true); }}>Settings</button>
  );

  // A sheet or Settings covers the window: what's behind can't be reached by keyboard or VoiceOver either
  const covered = creating || bringing || adding || briefing || tasking || settings || stopping || connecting;
  const agentsHere = (snap?.teams ?? []).filter((t) => t.team === team && t.state === "live").length;
  // Paper "stop the team (sheet)": whose question waits, and which teams on this Mac keep running.
  const asking = (team ? askingByTeam[team] : undefined) ?? (snap?.teams ?? []).filter((t) => t.team === team && t.status === "blocked" && t.role).map((t) => t.role!);
  const others = names.filter((n) => n !== team && !(snap?.teams ?? []).some((t) => t.team === n && t.machine));
  // Another team needs you: a coral dot by the machine name (Paper "another team needs you").
  const otherNeeds = teamsByMachine(snap, names, askingByTeam).some(([, g]) => g.teams.some((t) => t.name !== team && t.needs > 0));
  const canStop = shown === "window" && started && !away && !covered;
  useEffect(() => {
    if (!canStop) return;
    const onKey = (e: KeyboardEvent) => e.metaKey && e.key === "." && (e.preventDefault(), setStopping(true));
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [canStop]);
  const stop = async () => {
    setStopping(false);
    try {
      await stopTeam(team!);
    } catch (e) {
      setNotice(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="shell">
      {shown !== "first-run" && (
        <div className="shell-bar" data-tauri-drag-region inert={covered}>
          {/* Paper "agent selected (A)" top bar: the team switcher opens the This Mac menu. */}
          <MenuButton className="team-switch" width={360} ariaLabel={team ? `Team: ${team}, ${row?.machine ?? HERE}` : `Choose a team, ${HERE}`} label={<>
            <img className="brand" src={mark16} srcSet={`${mark32} 2x`} width="16" height="16" alt="" />
            <span className="team-name">{team ?? "Choose a team"}</span>
            <span className="where">{otherNeeds && <i className="needs-dot" aria-label="Another team needs you" />}{row?.machine ?? HERE} ⌄</span>
          </>}>
            {teamsByMachine(snap, names, askingByTeam).map(([machine, g], i) => (
              <div key={machine} role="group" aria-label={`On ${machine}`}>
                {i > 0 && <MenuDivider />}
                <MenuHeading aside={machine === HERE ? undefined : g.reachable ? <span className="ok">Connected</span> : "Can’t be reached"}>On {machine}</MenuHeading>
                {g.teams.map((t) => (
                  <MenuItem key={t.name} mono checked={t.name === team} onSelect={() => setPicked(t.name)}
                    hint={t.found ? "Outside Assieme" : t.agents ? <>{agents(t.agents)}{t.needs > 0 && <> · <span className="needs">{t.needs} need{t.needs === 1 ? "s" : ""} you</span></>}</> : "Stopped"}>
                    {t.name}
                  </MenuItem>
                ))}
                {machine !== HERE && <MenuNote>Keeps working while this Mac sleeps</MenuNote>}
              </div>
            ))}
            {names.length > 0 && <MenuDivider />}
            <MenuItem hint="⌘N" onSelect={() => setCreating(true)}>New team…</MenuItem>
            <MenuItem onSelect={() => setConnecting(true)}>Connect a machine…</MenuItem>
            {started && !away && <><MenuDivider /><MenuItem hint="⌘." onSelect={() => setStopping(true)}>Stop <code>{team}</code>…</MenuItem></>}
          </MenuButton>
          <div className="shell-grow" data-tauri-drag-region />
          <div className="shell-actions">
            {started && <button type="button" className="bar-action" disabled={away} onClick={() => setBriefing(true)}>Team brief</button>}
            {started && <Key size="sm" disabled={away} onClick={() => setAdding(true)}>+ Add agent</Key>}
            <MenuButton className="bar-action" align="end" label="Appearance">
              <MenuHeading>Look</MenuHeading>
              <MenuItem checked>Dark</MenuItem>
              <MenuItem checked={false} disabled hint="Coming soon">Light</MenuItem>
              <MenuDivider />
              <MenuHeading>Musicians</MenuHeading>
              {(["animated", "still", "off"] as MusicianMode[]).map((m) => (
                <MenuItem key={m} checked={musicians === m} onSelect={() => setMusicianMode(m)}>{m[0].toUpperCase() + m.slice(1)}</MenuItem>
              ))}
            </MenuButton>
            {settingsButton}
          </div>
        </div>
      )}
      {shown === "first-run" && !firstRunCovered && <div className="window-strip" data-tauri-drag-region inert={covered}>{settingsButton}</div>}
      {/* First run stays mounted so its snapshot poll keeps the team list fresh. */}
      <div className="shell-page" hidden={shown !== "first-run"} inert={covered}>
        <FirstRun pollMs={5000} onSnapshot={setSnap} onOpenTeam={openTeam} onLeave={() => setTab("window")} shown={shown === "first-run"} onCovering={setFirstRunCovered}
          onOpenSettings={(section) => { setSettingsAt(section); setSettings(true); }} />
      </div>
      {shown === "window" && (
        <div className="shell-page" inert={covered}>
          <Window team={team} starting={snap?.starting ?? []} open={open} boardKey={boardKey} paletteKey={paletteKey}
            onNewTeam={() => setCreating(true)} onNewTask={() => setTasking(true)}
            onMerged={(m) => { setNotice(""); setMerged(m); }} onDiscarded={setNotice} onBringOver={() => setBringing(true)}
            onOpenFixes={() => { setSettingsAt("fixes"); setSettings(true); }}
            onSettings={() => { setSettingsAt(undefined); setSettings(true); }}
            onAddAgent={started && !away ? () => setAdding(true) : undefined}
            onStopTeam={canStop ? () => setStopping(true) : undefined} />
        </div>
      )}
      {merged && (
        <Notice key={merged.undo} ms={120_000} onDone={() => setMerged(null)}
          action={<button type="button" onClick={() => undo(merged)}>Undo</button>}>
          Merged <strong>{merged.role}</strong> into {merged.base}. {merged.problem ?? `Its copy was cleaned up${merged.preview_stopped ? " and its preview stopped" : ""}.`}
          {merged.stash && <> Your own changes were set aside as “{merged.stash}”.</>} You can undo it for 24 hours.
        </Notice>
      )}
      {notifyOff && (
        <Notice ms={30_000} onDone={() => setNotifyOff(false)}
          action={<button type="button" onClick={() => void notificationSettingsOpen()}>Open notification settings</button>}>
          Notifications are off, so Assieme can’t tell you when an agent needs you.
        </Notice>
      )}
      {notice && <Notice key={notice} ms={8000} onDone={() => setNotice("")}>{notice}</Notice>}
      {creating && (
        <NewTeam key={draft?.id ?? "new"} clis={installedOf(snap?.clis)} draft={draft}
          onClose={() => { setCreating(false); setDraft(null); }} onStarted={(t) => { setJustStarted(t); askNotifications(); }}
          onAddAgent={(t) => { setCreating(false); setDraft(null); setPicked(t); setTab("window"); setAdding(true); }} />
      )}
      {bringing && (
        <BringOver onClose={() => setBringing(false)} onImported={(d) => { setBringing(false); setDraft(d); setCreating(true); }} />
      )}
      {adding && team && (
        <AddAgent team={team} roles={(snap?.teams ?? []).filter((t) => t.team === team && t.state === "live").map((t) => t.role ?? t.address)}
          clis={installedOf(snap?.clis)} onClose={() => setAdding(false)} />
      )}
      {briefing && team && <TeamBrief team={team} onClose={() => setBriefing(false)} />}
      {tasking && team && (
        <NewTask team={team} roles={(snap?.teams ?? []).filter((t) => t.team === team && t.state === "live").map((t) => t.role ?? t.address)}
          onClose={(added, note) => {
            setTasking(false);
            if (added) setBoardKey((k) => k + 1);
            if (note) setNotice(note);
          }} />
      )}
      {stopping && team && (
        <Sheet title={<>Stop <code>{team}</code>?</>} onClose={() => setStopping(false)}
          actions={<><Key onClick={() => void stop()}>Stop team</Key><Key kind="primary" onClick={() => setStopping(false)}>{agentsHere === 1 ? "Keep it running" : "Keep them running"}</Key></>}>
          <p>{agentsHere === 1 ? "1 agent stops. Its work stays in its own copy" : `${agents(agentsHere)} stop. Their work stays in their own copies`}, ready to review{asking.length > 0 && <>, and {list(asking.map((r) => <code key={r}>{r}</code>))}’s question{asking.length > 1 ? "s wait" : " waits"} for you</>}.
            {others.length > 0 && <> {list(others.map((t) => <code key={t}>{t}</code>))} keep{others.length > 1 ? "" : "s"} running on this Mac.</>}</p>
        </Sheet>
      )}
      {connecting && createPortal(
        <ConnectMachine onClose={() => setConnecting(false)} onUse={() => setConnecting(false)} />, document.body,
      )}
      {settings && (
        <Settings team={team} section={settingsAt} onClose={() => setSettings(false)}
          onDraft={(d) => { setSettings(false); setDraft(d); setCreating(true); }}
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
