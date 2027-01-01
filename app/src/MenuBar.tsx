import { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import {
  activityList, answerUndo, notificationSettingsOpen, menuFit, menuState, notificationsOff, notificationsPause, notificationsResume, onMenuOpened, onMenuState, onQuitAsk,
  listTeams, menuHide, paneAct, quitApp, quitCheck, quitSheet, serviceInstall, teamsByMachine, windowOpen,
  type ActivityRow, type HeldAnswer, type MachineTeams, type MenuButton, type MenuItem as MenuItemData, type MenuState, type MenuTeam, type TeamListing,
} from "./bridge";
import AgentFace from "./AgentFace";
import { MoreMenu } from "./AgentPanelMenu";
import { guessSeat, useBand } from "./band";
import { HeldLine } from "./MessageWaiting";
import Musician from "./Musician";
import StopTeamSheet, { assiemeTeams, kept, StopAllSheet } from "./StopTeamSheet";
import { useUpdateState, updateCheck, updateRestart, whatsNewInMain } from "./updates";
import { IconButton, Key, MenuDivider, MenuItem, MenuNote, Sheet, StatusMark, TextAction, Tooltip, withCode } from "./ui";
import "./tokens.css";
import "./MenuBar.css";
import { agentsCount, clock, errorText, tokens } from "./format";

const OPEN: MenuButton = { id: "open", label: "Open", kind: "reply" };

const Code = ({ children }: { children: ReactNode }) => <span className="mb-code">{children}</span>;

function Face({ team, role, state }: { team: string; role: string; state: string }) {
  const seat = useBand(team)[role] ?? guessSeat(role);
  return <span className="mb-face"><Musician instrument={seat.musician} state={state} role={role} noDot /></span>;
}

const clockAgo = (secondsAgo: number | null) => (secondsAgo === null ? "" : clock(new Date(Date.now() - secondsAgo * 1000)));

type Press = (t: string, i: MenuItemData, b: MenuButton) => void;

function Item({ team, item, press }: { team: string; item: MenuItemData; press: Press }) {
  // No Reply key here ("Give it a hint" is the one reply kept); an agent left with no key can still be opened.
  const answers = item.buttons.filter((b) => b.kind !== "reply" || b.id === "hint");
  const paused = item.buttons.some((b) => b.id === "hint" || b.id === "split"); // Assieme's fix didn't work and it paused the agent
  const text = paused ? item.text && withCode(item.text) : item.state === "asking" && `“${item.text}”`;
  // Paper "Menu bar and notifications": every agent that needs you is in the red card, with its answers as keys.
  return (
    <div className="mb-card">
      <Face team={team} role={item.role} state={item.state} />
      <div className="mb-card-body">
        <div className="mb-label">
          <StatusMark state="needs" />
          <span><Code>{item.role}</Code> {paused ? <>paused{item.since_s !== null && ` at ${clockAgo(item.since_s)}`}</> : item.state === "asking" ? "asks" : item.says}</span>
        </div>
        {text && <div>{text}</div>}
        {item.failed && <div className="mb-note" role="alert">{item.failed}</div>}
        <div className="mb-buttons">
          {(answers.length ? answers : [OPEN]).map((b) => <Key key={b.id} size="sm" kind="secondary" onClick={() => press(team, item, b)}>{b.label}</Key>)}
        </div>
      </div>
    </div>
  );
}

/** A team that needs you: its header line, then its cards. The count shows from two up: one card says it itself. */
function Team({ team, press }: { team: MenuTeam; press: Press }) {
  return (
    <>
      <div className="mb-head">
        <Code>{team.name}</Code>
        <span className="mb-mute mb-grow">{team.where !== "This Mac" && team.where}</span>
        {team.need > 1 && <span className="mb-need">{team.need} need you</span>}
      </div>
      {team.items.map((i) => <Item key={i.role} team={team.name} item={i} press={press} />)}
    </>
  );
}

/** An agent Assieme is checking on. */
function Helped({ team, role }: { team: string | null; role: string }) {
  const seat = useBand(team)[role] ?? guessSeat(role);
  return (
    <div className="mb-checking">
      <AgentFace instrument={seat.musician} />
      <span className="mb-helped"><Code>{role}</Code><StatusMark state="checking" /><span className="mb-assieme">Assieme is helping it</span></span>
    </div>
  );
}

/** What a team's row says. `where`: the machine it runs on, said when that isn't this Mac. */
export function teamHint({ review, working, agents, where }: { review?: number; working?: number; agents?: number; where?: string }) {
  const doing = review ? `${review} to review`
    : working !== undefined ? (working ? `${working} working` : "none working")
    : agents !== undefined ? `${agents} agent${agents === 1 ? "" : "s"}` : "all quiet";
  return where && where !== "This Mac" ? `${doing} on \`${where}\`` : doing;
}

/** A team nobody waits on: a row with its name in code and what it is doing. */
const TeamRow = ({ name, ...team }: { name: string } & Parameters<typeof teamHint>[0]) =>
  <MenuItem mono hint={withCode(teamHint(team))} onSelect={() => void windowOpen({ team: name })}>{name}</MenuItem>;

/** The window's height for a panel this high with `teams` running here: as high as the panel, and room for the three dots'
 *  menu and Stop team's list, which a short panel can't hold. What is past the panel is see-through. */
export function windowHeight(panel: number, teams: number) {
  const p = Math.min(panel, 640);
  return Math.max(p + (p >= 224 ? 48 : 192), 36 * teams + 24);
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
      <p>{agentsCount(n)} in {list} stop{n === 1 && "s"}. {kept(n, asking.map((i) => i.role))}</p>
      <p>
        {away.map((t) => <Fragment key={t.name}><Code>{t.name}</Code> keeps running on <Code>{t.where}</Code>. </Fragment>)}
        Scheduled runs wait until you open Assieme again.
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
  const [row, setRow] = useState<number | null>(null); // the middle of the row that asked; null: asked from outside the panel
  const chosen = useRef(0); // the middle of the last menu row pressed, read before its menu closes
  const ask = useRef<HTMLDivElement>(null);
  const [openings, setOpenings] = useState(0); // a new one each time the panel opens, so no menu is left open
  const panel = useRef<HTMLDivElement>(null);
  const rows = useRef<HTMLDivElement>(null);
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
    const stop = onMenuOpened(() => { opened.current = false; setOpenings((n) => n + 1); setNote(""); setUnsure(""); setHeld(false); setSent(null); setAsked(false); setQuitting(null); setEnding(null); setEndingAll(null); refresh(); }); // a sheet left up when the panel hid
    const pushed = onMenuState((got) => { if (got) { setM(got); setOff(false); } });
    const t = setInterval(() => { if (document.hasFocus()) refresh(); }, pollMs);
    return () => { clearInterval(t); void stop.then((f) => f()); void pushed.then((f) => f()); };
  }, [pollMs, refresh]);

  const here = machines.filter((x) => x.machine === null).flatMap((x) => x.teams.filter((t) => t.running));
  useLayoutEffect(() => {
    if (panel.current && !quitting && !asking) void menuFit(windowHeight(panel.current.scrollHeight, here.length)).catch(() => {});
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

  /** Opens the window for a question: beside the panel when the panel asked, else on its own. */
  const room = async (fromPanel: boolean) => {
    await (fromPanel ? quitSheet(true, true) : quitSheet(true));
    setRow(fromPanel ? chosen.current : null);
  };
  /** Quit Assieme…: asks first while agents run on this Mac, because quitting then stops them. */
  const quit = async (fromPanel: boolean) => {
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
      await room(fromPanel);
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
    const off = onQuitAsk(() => void quitRef.current(false));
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
      await room(true);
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
      await room(true);
      setEndingAll(teams);
    } catch (e) {
      setNote(errorText(e));
    }
  };
  const closeStop = useCallback(() => { setEnding(null); setEndingAll(null); void quitSheet(false); }, []);
  /** Whether the question can still be answered: not while it is stopping agents. */
  const answerable = () => !!ask.current?.querySelector('button:not(:disabled, [aria-disabled="true"])');
  /** Escape, or a press outside: a question first, with its safe answer; else the panel hides, like any menu. */
  const dismiss = () => {
    if (!quitting && !asking) return void menuHide().catch(() => {});
    if (!answerable()) return;
    if (quitting) keepRunning(); else closeStop();
  };
  const dismissRef = useRef(dismiss);
  dismissRef.current = dismiss;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") dismissRef.current(); };
    const press = (e: MouseEvent) => { // on the window's see-through part: outside the panel and the question, as far as the person sees
      const t = e.target as HTMLElement;
      if (t === document.documentElement || t === document.body || t.id === "root" || t.classList.contains("ui-scrim")) dismissRef.current();
    };
    window.addEventListener("keydown", onKey);
    document.addEventListener("mousedown", press);
    return () => { window.removeEventListener("keydown", onKey); document.removeEventListener("mousedown", press); };
  }, []);

  // The team rows are one menu: the arrow keys, Home and End move between them, and one of them is the Tab stop (a roving
  // tabindex that follows focus).
  const teamRows = () => [...(rows.current?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];
  const moveInRows = (e: React.KeyboardEvent) => {
    const items = teamRows();
    const at = items.indexOf(document.activeElement as HTMLElement);
    const to = e.key === "ArrowDown" ? at + 1 : e.key === "ArrowUp" ? at - 1 : e.key === "Home" ? 0 : e.key === "End" ? -1 : null;
    if (to === null || at < 0) return;
    e.preventDefault();
    items[(to + items.length) % items.length].focus();
  };
  const rove = (e?: React.FocusEvent) => {
    const items = teamRows();
    const stop = (e && items.find((i) => i === e.target)) || items[0];
    for (const i of items) i.tabIndex = i === stop ? 0 : -1;
  };
  /** On opening: a card's keys are left to Tab; else the first team row, else Open Assieme, has focus. */
  const focusFirst = () => {
    const box = panel.current;
    if (!box || box.contains(document.activeElement) || box.querySelector(".mb-card button")) return;
    (teamRows()[0] ?? box.querySelector<HTMLElement>(".mb-open button"))?.focus();
  };
  useLayoutEffect(() => {
    rove();
    if (m && !opened.current) { opened.current = true; focusFirst(); }
  });
  const day = new Date().toLocaleDateString("sv"); // yyyy-mm-dd, as Activity's rows carry it
  const fixed = m ? fixes.filter((r) => r.day === day && r.outcome === "fixed").length : null;
  const needing = new Set((m?.teams ?? []).flatMap((t) => t.items.map((i) => `${t.name}|${i.role}`)));
  const checking = fixes.filter((r) => r.outcome === "checking" && r.agent && !needing.has(`${r.team}|${r.agent}`));
  const known = new Set((m?.teams ?? []).map((t) => t.name));
  const elsewhere = machines.filter((x) => x.machine !== null && x.reachable).flatMap((x) => x.teams.filter((t) => t.running && !known.has(t.name)).map((t) => ({ ...t, label: x.label })));
  const spent = !m || off ? "" : m.paused_until ? `Paused until ${m.paused_until}`
    : m.spend_tokens === null ? "" : m.spend_tokens ? `${tokens(m.spend_tokens)} tokens today` : "No tokens used today";
  const fixedToday = fixed && !m?.paused_until ? `Assieme fixed ${fixed} problem${fixed === 1 ? "" : "s"} today` : "";
  const noBell = !m || off || muted; // nothing would be notified, so there is no pause to start or end
  const busy = !!m && (m.teams.length > 0 || elsewhere.length > 0);

  const question = quitting ? (
    <Sheet title="Stop agents and quit?" onClose={keepRunning}
      actions={<><Key disabled={stopping} onClick={() => void stopAndQuit()}>Stop agents and quit</Key><Key kind="primary" disabled={stopping} onClick={keepRunning}>Don’t quit</Key></>}>
      <div className="mb-quit"><QuitText agents={quitting} teams={m?.teams ?? []} /></div>
      {quitError && <p className="error" role="alert">{quitError}</p>}
    </Sheet>
  ) : ending ? <StopTeamSheet {...ending} onClose={closeStop} /> : endingAll ? <StopAllSheet teams={endingAll} onClose={closeStop} /> : null;
  const beside = !!question && row !== null;

  const needy = (m?.teams ?? []).filter((t) => t.need);
  const quiet = (m?.teams ?? []).filter((t) => !t.need);
  const agentsOf = (name: string) => here.find((t) => t.name === name)?.agents;
  const topGroup = needy.length > 0 || checking.length > 0;
  const teamsGroup = quiet.length > 0 || elsewhere.length > 0 || (m && !busy);
  const list = (
    <div className="mb-panel" ref={panel} inert={!!question}
      onClickCapture={(e) => { const r = (e.target as HTMLElement).closest('[role="menuitem"]')?.getBoundingClientRect(); if (r) chosen.current = r.top + r.height / 2; }}>
      {update?.state === "ready" && update.version && (
        <>
          <div className="mb-update">
            <div className="mb-update-text">
              <strong>Assieme {update.version} is ready</strong>
              <span className="mb-mute">Agents keep running</span>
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
            <span className="mb-grow">Sent to <Code>{sent.role}</Code>: “{sent.text}”</span>
            <Tooltip text={`Until ${sent.role} reads it`}><TextAction size="sm" onClick={() => void undoSent()}>Undo</TextAction></Tooltip>
          </div>
          <MenuDivider />
        </>
      )}
      {off && (
        <>
          <div className="mb-row">
            <StatusMark state="note" />
            <span className="mb-grow mb-service">Background service stopped</span>
            <Key size="sm" disabled={starting} onClick={() => void startService()}>Start</Key>
          </div>
          <MenuNote>Agents keep running, without fixes or notifications</MenuNote>
          <MenuDivider />
        </>
      )}
      {!off && muted && (
        <>
          <div className="mb-row">
            <StatusMark state="needs" />
            <span className="mb-grow mb-note">Mac notifications are off</span>
            <Key size="sm" onClick={() => void notificationSettingsOpen()}>Turn on</Key>
          </div>
          <MenuDivider />
        </>
      )}
      {needy.map((t) => <Team key={t.name} team={t} press={press} />)}
      {checking.map((r) => <Helped key={r.id ?? r.agent} team={r.team ?? null} role={r.agent!} />)}
      {topGroup && teamsGroup && <MenuDivider />}
      {m && !busy && <div className="mb-none">No team is running</div>}
      {(quiet.length > 0 || elsewhere.length > 0) && (
        <div className="mb-menu" role="menu" aria-label="Teams" ref={rows} onKeyDown={moveInRows} onFocus={rove}>
          {quiet.map((t) => <TeamRow key={t.name} name={t.name} review={t.review} working={t.working} agents={agentsOf(t.name)} where={t.where} />)}
          {elsewhere.map((t) => <TeamRow key={t.name} name={t.name} agents={t.agents} where={t.label} />)}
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
      {(topGroup || teamsGroup || note || unsure || held) && <MenuDivider />}
      <div className="mb-foot">
        <span className="mb-open"><TextAction size="sm" align="start" onClick={() => void windowOpen()}>Open Assieme</TextAction></span>
        {spent && (fixedToday
          ? <Tooltip text={fixedToday}><span className="mb-spent" tabIndex={0}>{spent}</span></Tooltip>
          : <span className="mb-spent">{spent}</span>)}
        <IconButton icon={off || muted || m?.paused_until ? "bell-off" : "bell"} aria-disabled={noBell || undefined}
          onClick={() => !noBell && void pause(m.paused_until ? notificationsResume : notificationsPause)} />
        <MoreMenu key={openings} label="More">
          {!off && here.length > 0 && <>
            <MenuItem submenu={<>{here.map((t) => <MenuItem key={t.name} mono onSelect={() => void askStop(t.name)}>{t.name}</MenuItem>)}</>}>Stop team</MenuItem>
            {here.length > 1 && <MenuItem onSelect={() => void askStopAll()}>Stop all teams…</MenuItem>}
            <MenuDivider />
          </>}
          {update?.state === "ready" && update.version ? <MenuItem onSelect={whatsNew}>What’s new in {update.version}</MenuItem>
            : update?.state === "checking" ? <MenuItem disabled>Checking for updates…</MenuItem>
            : update?.state === "downloading" ? <MenuItem disabled>Downloading {update.version}…</MenuItem>
            : <MenuItem keepOpen hint={asked && update?.state === "latest" ? `${update.current} is the latest` : asked && update?.state === "failed" ? "Couldn’t reach GitHub" : undefined}
              onSelect={checkUpdates}>Check for updates…</MenuItem>}
          <MenuDivider />
          <MenuItem onSelect={() => void quit(true)}>Quit Assieme…</MenuItem>
        </MoreMenu>
      </div>
    </div>
  );
  return (
    <>
      {(!question || beside) && list}
      {question && (
        <div className={`mb-ask${beside ? " beside" : ""}`} ref={ask} style={{ "--mb-top": `${Math.max(0, (row ?? 0) - 36)}px` } as CSSProperties}
          onKeyDownCapture={(e) => { if (e.key === "Escape" && !answerable()) e.stopPropagation(); }}>
          {question}
        </div>
      )}
    </>
  );
}
