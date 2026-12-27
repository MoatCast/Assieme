import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  activityList, answerUndo, notificationSettingsOpen, menuFit, menuState, notificationsOff, notificationsPause, notificationsResume, onMenuOpened, onMenuState, onQuitAsk,
  listTeams, menuHide, paneAct, quitApp, quitCheck, quitSheet, serviceInstall, teamsByMachine, windowOpen,
  type ActivityRow, type HeldAnswer, type MachineTeams, type MenuButton, type MenuItem as MenuItemData, type MenuState, type MenuTeam, type TeamListing,
} from "./bridge";
import { guessSeat, useBand } from "./band";
import { HeldLine } from "./MessageWaiting";
import Musician from "./Musician";
import StopTeamSheet, { assiemeTeams, StopAllSheet } from "./StopTeamSheet";
import { useUpdateState, updateCheck, updateRestart, whatsNewInMain } from "./updates";
import { Key, MenuDivider, MenuItem, MenuNote, Sheet, StatusMark, TextAction, withCode } from "./ui";
import "./tokens.css";
import "./MenuBar.css";
import { clock, errorText, tokens } from "./format";

const OPEN: MenuButton = { id: "open", label: "Open", kind: "reply" };

const Code = ({ children }: { children: ReactNode }) => <span className="mb-code">{children}</span>;

function Face({ team, role, state }: { team: string; role: string; state: string }) {
  const seat = useBand(team)[role] ?? guessSeat(role);
  return <span className="mb-face"><Musician instrument={seat.musician} state={state} role={role} noDot /></span>;
}

const clockAgo = (secondsAgo: number | null) => (secondsAgo === null ? "" : clock(new Date(Date.now() - secondsAgo * 1000)));

type Press = (t: string, i: MenuItemData, b: MenuButton) => void;

function Item({ team, item, press }: { team: string; item: MenuItemData; press: Press }) {
  const buttons = item.buttons.length ? item.buttons : [OPEN]; // an agent Assieme can only watch: you can still go and look
  if (item.buttons.some((b) => b.id === "hint" || b.id === "split")) // Assieme's fix didn't work and it paused the agent
    return (
      <div className="mb-card">
        <Face team={team} role={item.role} state={item.state} />
        <div className="mb-card-body">
          <div className="mb-label"><StatusMark state="needs" /><span><Code>{item.role}</Code> paused{item.since_s !== null && ` at ${clockAgo(item.since_s)}`}</span></div>
          {item.text && <div>{withCode(item.text)}</div>}
          <div>{buttons.map((b) => <TextAction key={b.id} size="sm" onClick={() => press(team, item, b)}>{b.label}{b.id === "hint" && " ›"}</TextAction>)}</div>
        </div>
      </div>
    );
  // Paper "Menu bar and notifications": every agent that needs you is in the red card, with its answers as keys.
  return (
    <div className="mb-card">
      <Face team={team} role={item.role} state={item.state} />
      <div className="mb-card-body">
        {item.state === "asking"
          ? <><div className="mb-label"><StatusMark state="needs" /><span><Code>{item.role}</Code> asks</span></div><div>“{item.text}”</div></>
          : <div className="mb-label"><StatusMark state="needs" /><span><Code>{item.role}</Code> {item.says}</span></div>}
        {item.failed && <div className="mb-note" role="alert">{item.failed}</div>}
        <div className="mb-buttons">
          {buttons.map((b) => <Key key={b.id} size="sm" kind="secondary" onClick={() => press(team, item, b)}>{b.label}</Key>)}
        </div>
      </div>
    </div>
  );
}

/** A team that needs you: its header line, then its cards. */
function Team({ team, press }: { team: MenuTeam; press: Press }) {
  return (
    <>
      <div className="mb-head">
        <Code>{team.name}</Code>
        <span className="mb-mute mb-grow">{team.where !== "This Mac" && team.where}</span>
        <span className="mb-need">{team.need} need{team.need === 1 ? "s" : ""} you</span>
      </div>
      {team.items.map((i) => <Item key={i.role} team={team.name} item={i} press={press} />)}
    </>
  );
}

/** A team nobody waits on: a row with its name in code and what it is doing; `where` under it for another machine. */
function QuietTeam({ team, agents }: { team: MenuTeam; agents: number | undefined }) {
  const hint = team.review ? `${team.review} change${team.review === 1 ? "" : "s"} to review` : agents !== undefined ? `${agents} agent${agents === 1 ? "" : "s"} working` : "all quiet";
  const away = team.where !== "This Mac";
  return <MenuItem mono hint={hint} detail={away ? `On ${team.where}` : undefined} onSelect={() => void windowOpen({ team: team.name })}>{team.name}</MenuItem>;
}

/** "Today: 4.2M tokens, Assieme fixed 2 problems". `fixed`: what Assieme fixed today, null while unknown. */
export function today(m: MenuState, fixed: number | null) {
  const fixes = fixed ? `Assieme fixed ${fixed} problem${fixed === 1 ? "" : "s"}` : "";
  if (m.spend_tokens === null) return fixes ? `Today: ${fixes}` : "";
  if (!m.spend_tokens) return "No tokens used yet today";
  return `Today: ${tokens(m.spend_tokens)} tokens${fixes ? `, ${fixes}` : ""}`;
}

/** What Quit Assieme… asks while agents run (Paper "Menu bar: quitting while agents run"). `agents`: each one's team. */
export function QuitText({ agents, teams }: { agents: string[]; teams: MenuTeam[] }) {
  const n = agents.length;
  const names = [...new Set(agents)];
  const away = teams.filter((t) => t.where !== "This Mac");
  const asking = teams.filter((t) => t.where === "This Mac").flatMap((t) => t.items).filter((i) => i.state === "asking");
  const list = names.map((x, i) => <span key={x}>{i === 0 ? "" : i === names.length - 1 ? " and " : ", "}<Code>{x}</Code></span>);
  return (
    <>
      <p>{n} agent{n === 1 ? "" : "s"} in {list} {n === 1 ? "is" : "are"} running on this Mac. Quitting stops them and Assieme’s background service. Their work stays in their copies.</p>
      {away.map((t) => <p key={t.name}><Code>{t.name}</Code> keeps running on <Code>{t.where}</Code>.</p>)}
      <p>
        {asking.length === 1 ? <><Code>{asking[0].role}</Code>’s question stays open for you. </>
          : asking.length > 1 ? `${asking.length} questions stay open for you. ` : ""}
        Scheduled runs don’t start until you open Assieme again.
      </p>
    </>
  );
}

/** The panel under the menu bar icon (Paper "Menu bar and notifications"). */
export default function MenuBar({ pollMs = 5000 }: { pollMs?: number }) {
  const [m, setM] = useState<MenuState | null>(null);
  const [note, setNote] = useState("");
  const [held, setHeld] = useState(false); // the message of the button pressed waits for the person's unsent text
  const [off, setOff] = useState(false);
  const [muted, setMuted] = useState(false);
  const [fixes, setFixes] = useState<ActivityRow[]>([]);
  const [machines, setMachines] = useState<MachineTeams[]>([]);
  const [quitting, setQuitting] = useState<string[] | null>(null);
  const [starting, setStarting] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [quitError, setQuitError] = useState(""); // why "Stop agents and quit" failed, on its sheet
  const [unsure, setUnsure] = useState(""); // why it can't tell whether agents run, or the service didn't stop: Quit anyway is offered beside it
  const [sent, setSent] = useState<HeldAnswer | null>(null); // the answer just sent from the panel, until Undo or the panel hides
  const [asked, setAsked] = useState(false); // Check for updates… was pressed: its answer stays until the panel closes
  const update = useUpdateState();
  const [ending, setEnding] = useState<{ team: string; agents: number; asking: string[]; others: string[] } | null>(null); // Stop team asks
  const [endingAll, setEndingAll] = useState<TeamListing[] | null>(null); // Stop all teams asks
  const asking = !!ending || !!endingAll;
  const panel = useRef<HTMLDivElement>(null);
  const opened = useRef(false); // focus has been placed since the panel last opened

  const refresh = useCallback(() => {
    menuState().then((got) => { setM(got); setOff(false); }).catch(() => setOff(true));
    notificationsOff().then(setMuted).catch(() => {});
    activityList(null, "auto").then((r) => setFixes(r.rows)).catch(() => {});
    teamsByMachine().then((r) => setMachines(r.machines)).catch(() => {});
  }, []);

  useEffect(() => {
    document.documentElement.classList.add("menu-window");
    refresh();
    const stop = onMenuOpened(() => { opened.current = false; setNote(""); setUnsure(""); setHeld(false); setSent(null); setAsked(false); setQuitting(null); setEnding(null); setEndingAll(null); refresh(); }); // a sheet left up when the panel hid
    const pushed = onMenuState((got) => { if (got) { setM(got); setOff(false); } });
    const t = setInterval(() => { if (document.hasFocus()) refresh(); }, pollMs);
    return () => { clearInterval(t); void stop.then((f) => f()); void pushed.then((f) => f()); };
  }, [pollMs, refresh]);

  useLayoutEffect(() => {
    if (panel.current && !quitting && !asking) void menuFit(panel.current.scrollHeight).catch(() => {});
  });

  const press: Press = async (team, item, b) => {
    if (b.kind === "reply" || !item.fix) return windowOpen({ team, role: item.role, view: "terminals" });
    setNote("");
    setHeld(false);
    try {
      const r = await paneAct({ team, role: item.role, fix: item.fix, button: b.id });
      if (!r.ok) setNote(r.detail);
      if (r.waiting) setHeld(true);
      if (r.held) setSent(r.held);
    } catch (e) {
      setNote(errorText(e));
    }
    refresh();
  };

  const undoSent = async () => {
    if (!sent) return;
    try {
      const r = await answerUndo(sent.id);
      if (r.ok) setSent(null);
      else setNote(r.detail);
    } catch (e) {
      setNote(errorText(e));
    }
    refresh();
  };

  const checkUpdates = () => {
    setAsked(true);
    void updateCheck().catch(() => {});
  };
  const whatsNew = () => void whatsNewInMain().then(() => menuHide()).catch(() => {});

  const pause = async (run: () => Promise<MenuState>) => {
    try { setM(await run()); } catch { setOff(true); }
  };

  const startService = async () => {
    setStarting(true);
    try { await serviceInstall(); refresh(); } catch (e) { setNote(errorText(e)); }
    setStarting(false);
  };

  /** Quit Assieme…: asks first while agents run on this Mac, because quitting then stops them. */
  const quit = async () => {
    setNote("");
    setUnsure("");
    setQuitError("");
    let agents: string[];
    try {
      agents = await quitCheck();
      if (!agents.length) return await quitApp(true); // nothing to keep running: the service stops too
    } catch (e) { // its answer is on the panel: an open sheet would hide it
      setQuitting(null);
      setEnding(null);
      setEndingAll(null);
      return setUnsure(errorText(e));
    }
    try {
      await quitSheet(true);
      setQuitting(agents);
    } catch (e) {
      setNote(errorText(e));
    }
  };
  /** Only the app closes: the service and any agents are left as they are. */
  const quitAnyway = () => void quitApp(false).catch((e) => setNote(errorText(e)));
  // A quit from the Dock or the app switcher arrives here, so it asks first too.
  const quitRef = useRef(quit);
  quitRef.current = quit;
  useEffect(() => {
    const off = onQuitAsk(() => void quitRef.current());
    return () => { void off.then((f) => f()); };
  }, []);
  const keepRunning = () => { setQuitting(null); void quitSheet(false); };
  const stopAndQuit = async () => {
    if (stopping) return;
    setStopping(true);
    setQuitError("");
    try { await quitApp(true); } catch (e) { setStopping(false); setQuitError(errorText(e)); }
  };
  /** Stop team…: the window's question, from the service's own list. */
  const askStop = async (team: string) => {
    setNote("");
    try {
      const here = (await listTeams()).teams.filter((t) => !(t as { machine?: string }).machine);
      const t = here.find((x) => x.name === team && x.kind === "assieme");
      if (!t) return refresh(); // it stopped meanwhile
      await quitSheet(true);
      setEnding({ team, agents: t.agents, asking: t.asking ?? [], others: here.filter((x) => x.name !== team).map((x) => x.name) });
    } catch (e) {
      setNote(errorText(e));
    }
  };
  const askStopAll = async () => {
    setNote("");
    try {
      const { teams } = await listTeams();
      if (!assiemeTeams(teams).here.length) return refresh(); // they stopped meanwhile
      await quitSheet(true);
      setEndingAll(teams);
    } catch (e) {
      setNote(errorText(e));
    }
  };
  const closeStop = useCallback(() => { setEnding(null); setEndingAll(null); void quitSheet(false); }, []);
  // Escape closes the panel, like any menu; with a sheet open it closes the sheet first.
  useEffect(() => {
    if (quitting) return;
    const onKey = (e: KeyboardEvent) => { 
      if (e.key !== "Escape") return;
      if (!asking) void menuHide().catch(() => {});
      else if (panel.current?.querySelector("button:not(:disabled)")) closeStop(); // not while teams are being stopped
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quitting, asking, closeStop]);
  useEffect(() => {
    if (!quitting) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !stopping) keepRunning(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quitting, stopping]);

  // The panel is a menu: its items take no Tab stop of their own, so the arrow keys move between them.
  // The panel is menus between ordinary content: the arrow keys, Home and End move between all their items.
  const moveInPanel = (e: React.KeyboardEvent) => {
    const items = menuItems();
    if (!items.length || (e.target as HTMLElement).closest("[data-popover]")) return;
    const at = items.indexOf(document.activeElement as HTMLElement);
    const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? -1 : null;
    if (to === null || at < 0) return;
    e.preventDefault();
    items[(to + items.length) % items.length].focus();
  };
  // MenuItem takes no Tab stop of its own: the first enabled item of the panel is the one stop (a roving tabindex that follows
  // focus), so Tab reaches the menu after any card keys above it. Where nothing above has a key, focus starts on it.
  const menuItems = () => [...(panel.current?.querySelectorAll<HTMLElement>('[role^="menuitem"]:not(:disabled)') ?? [])].filter((i) => !i.closest("[data-popover]"));
  const rove = (e?: React.FocusEvent) => {
    const items = menuItems();
    const stop = (e && items.find((i) => i === e.target)) || items[0];
    for (const i of items) i.tabIndex = i === stop ? 0 : -1;
  };
  const focusMenu = () => {
    const first = menuItems()[0];
    if (!first || panel.current?.contains(document.activeElement)) return;
    const keysAbove = [...panel.current!.querySelectorAll<HTMLElement>("button:not(:disabled)")].some((b) => !b.getAttribute("role")?.startsWith("menuitem") && !!(first.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_PRECEDING));
    if (!keysAbove) first.focus();
  };
  useLayoutEffect(() => {
    rove();
    if (m && !opened.current) { opened.current = true; focusMenu(); }
  });
  const day = new Date().toLocaleDateString("sv"); // yyyy-mm-dd, as Activity's rows carry it
  const fixed = m ? fixes.filter((r) => r.day === day && r.outcome === "fixed").length : null;
  const needing = new Set((m?.teams ?? []).flatMap((t) => t.items.map((i) => `${t.name}|${i.role}`)));
  const checking = fixes.filter((r) => r.outcome === "checking" && r.agent && !needing.has(`${r.team}|${r.agent}`));
  const known = new Set((m?.teams ?? []).map((t) => t.name));
  const elsewhere = machines.filter((x) => x.machine !== null && x.reachable).flatMap((x) => x.teams.filter((t) => t.running && !known.has(t.name)).map((t) => ({ ...t, label: x.label })));
  const here = machines.filter((x) => x.machine === null).flatMap((x) => x.teams.filter((t) => t.running));
  const line = m && today(m, fixed);
  const busy = !!m && (m.teams.length > 0 || elsewhere.length > 0);

  if (quitting)
    return (
      <div ref={panel}>
        <Sheet title="Stop agents and quit?" onClose={keepRunning}
          actions={<><Key disabled={stopping} onClick={() => void stopAndQuit()}>Stop agents and quit</Key><Key kind="primary" disabled={stopping} onClick={keepRunning}>Don’t quit</Key></>}>
          <div className="mb-quit"><QuitText agents={quitting} teams={m?.teams ?? []} /></div>
          {quitError && <p className="error" role="alert">{quitError}</p>}
        </Sheet>
      </div>
    );

  if (ending)
    return <div ref={panel}><StopTeamSheet {...ending} onClose={closeStop} /></div>;
  if (endingAll) return <div ref={panel}><StopAllSheet teams={endingAll} onClose={closeStop} /></div>;

  const needy = (m?.teams ?? []).filter((t) => t.need);
  const quiet = (m?.teams ?? []).filter((t) => !t.need);
  const agentsOf = (name: string) => here.find((t) => t.name === name)?.agents;
  const topGroup = off || needy.length > 0 || checking.length > 0;
  const teamsGroup = quiet.length > 0 || elsewhere.length > 0 || (m && !busy);
  return (
    <div className="mb-panel" ref={panel} onKeyDown={moveInPanel} onFocus={rove}>
      {update?.state === "ready" && update.version && (
        <>
          <div className="mb-update">
            <div className="mb-update-text">
              <strong>Assieme {update.version} is ready</strong>
              <span>Your agents keep running while it restarts.</span>
              <TextAction size="sm" onClick={whatsNew}>What’s new</TextAction>
            </div>
            <Key size="sm" onClick={() => void updateRestart().catch((e) => setNote(errorText(e)))}>Restart to update</Key>
          </div>
          <MenuDivider />
        </>
      )}
      {sent && !m?.teams.some((t) => t.items.some((i) => i.role === sent.role && i.failed)) && (
        <>
          <div className="mb-sent">
            <StatusMark state="done" />
            <div className="mb-grow">
              <div>Sent to <Code>{sent.role}</Code>: “{sent.text}”</div>
              <div className="mb-mute">Undo until <Code>{sent.role}</Code> reads it</div>
            </div>
            <TextAction size="sm" onClick={() => void undoSent()}>Undo</TextAction>
          </div>
          <MenuDivider />
        </>
      )}
      {off && (
        <div className="mb-row">
          <StatusMark state="note" />
          <span className="mb-grow mb-service">Assieme’s background service isn’t running.</span>
          <Key size="sm" disabled={starting} onClick={() => void startService()}>Start the service</Key>
        </div>
      )}
      {off && <MenuNote>Your agents keep running, but no fixes or notifications reach you until it starts.</MenuNote>}
      {needy.map((t) => <Team key={t.name} team={t} press={press} />)}
      {checking.map((r) => (
        <div className="mb-checking" key={r.id ?? r.agent}>
          {r.team && <Face team={r.team} role={r.agent!} state="checking" />}
          <Code>{r.agent}</Code>
          <span className="mb-assieme"><StatusMark state="checking" /> Assieme is helping it</span>
        </div>
      ))}
      {topGroup && teamsGroup && <MenuDivider />}
      {m && !busy && <div className="mb-none">No team is running</div>}
      {(quiet.length > 0 || elsewhere.length > 0) && (
        <div className="mb-menu" role="menu" aria-label="Teams">
          {quiet.map((t) => <QuietTeam key={t.name} team={t} agents={agentsOf(t.name)} />)}
          {elsewhere.map((t) => <MenuItem key={t.name} mono hint={`${t.agents} agent${t.agents === 1 ? "" : "s"} working`} detail={`On ${t.label}`}
            onSelect={() => void windowOpen({ team: t.name })}>{t.name}</MenuItem>)}
        </div>
      )}
      {note && <div className="mb-row mb-note" role="alert">{note}</div>}
      {unsure && (
        <div className="mb-row">
          <span className="mb-grow mb-note" role="alert">{unsure} If you quit anyway, any running agents keep running.</span>
          <Key size="sm" onClick={quitAnyway}>Quit anyway</Key>
        </div>
      )}
      {held && <div className="mb-row"><HeldLine /></div>}
      {(topGroup || teamsGroup) && <MenuDivider />}
      {!off && muted && (
        <div className="mb-row">
          <StatusMark state="needs" />
          <span className="mb-grow mb-note">Mac notifications are off for Assieme.</span>
          <Key size="sm" onClick={() => void notificationSettingsOpen()}>Turn on</Key>
        </div>
      )}
      <div className="mb-menu" role="menu" aria-label="Assieme">
      <MenuItem onSelect={() => void windowOpen()}>Open Assieme</MenuItem>
      {m?.paused_until
        ? <MenuItem hint={`Paused until ${m.paused_until}`} onSelect={() => void pause(notificationsResume)}>Resume notifications</MenuItem>
        : <MenuItem disabled={!m || off} onSelect={() => void pause(notificationsPause)}>Pause notifications for 1 hour</MenuItem>}
      {line && <MenuNote>{line}</MenuNote>}
      {!off && here.length > 0 && <>
        <MenuDivider />
        <MenuItem submenu={<>{here.map((t) => <MenuItem key={t.name} mono onSelect={() => void askStop(t.name)}>{t.name}</MenuItem>)}</>}>Stop team</MenuItem>
      </>}
      {!off && here.length > 1 && <><MenuDivider /><MenuItem onSelect={() => void askStopAll()}>Stop all teams…</MenuItem></>}
      {update?.state !== "ready" && (
        <>
          <MenuDivider />
          {update?.state === "checking"
            ? <MenuItem disabled>Checking for updates…</MenuItem>
            : update?.state === "downloading" ? <MenuItem disabled>Downloading {update.version}…</MenuItem>
            : <MenuItem hint={asked && update?.state === "latest" ? `${update.current} is the latest` : asked && update?.state === "failed" ? "Couldn’t reach GitHub" : undefined}
              onSelect={checkUpdates}>Check for updates…</MenuItem>}
        </>
      )}
      <MenuDivider />
      <MenuItem onSelect={() => void quit()}>Quit Assieme…</MenuItem>
      </div>
    </div>
  );
}
