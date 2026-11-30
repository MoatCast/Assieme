import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import {
  activityList, notificationSettingsOpen, menuFit, menuState, notificationsOff, notificationsPause, notificationsResume, onMenuOpened, onMenuState, onQuitAsk,
  menuHide, paneAct, quitApp, quitCheck, quitSheet, serviceInstall, teamsByMachine, windowOpen,
  type ActivityRow, type MachineTeams, type MenuButton, type MenuItem, type MenuState, type MenuTeam,
} from "./bridge";
import { guessSeat, useBand } from "./band";
import { tokens } from "./listModel";
import Musician from "./Musician";
import { Key, Sheet, TextAction } from "./ui";
import "./tokens.css";
import "./MenuBar.css";

const OPEN: MenuButton = { id: "open", label: "Open", kind: "reply" };

const Code = ({ children }: { children: ReactNode }) => <span className="mb-code">{children}</span>;

function Face({ team, role, state }: { team: string; role: string; state: string }) {
  const seat = useBand(team)[role] ?? guessSeat(role);
  return <span className="mb-face"><Musician instrument={seat.musician} state={state} role={role} scale={1} noDot /></span>;
}

const clock = (secondsAgo: number | null) => {
  if (secondsAgo === null) return "";
  const d = new Date(Date.now() - secondsAgo * 1000);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
};

type Press = (t: string, i: MenuItem, b: MenuButton) => void;

function Item({ team, item, press }: { team: string; item: MenuItem; press: Press }) {
  const buttons = item.buttons.length ? item.buttons : [OPEN]; // an agent Assieme can only watch: you can still go and look
  const keys = (
    <div className="mb-buttons">
      {buttons.map((b, i) => <Key key={b.id} size="sm" kind={i === 0 ? "primary" : "secondary"} onClick={() => press(team, item, b)}>{b.label}</Key>)}
    </div>
  );
  if (item.buttons.some((b) => b.id === "hint")) // Assieme's fix didn't work and it paused the agent
    return (
      <div className="mb-paused">
        <Face team={team} role={item.role} state={item.state} />
        <div className="mb-grow">
          <div><Code>{item.role}</Code> paused{item.since_s !== null && ` at ${clock(item.since_s)}`}</div>
          {buttons.map((b) => <TextAction key={b.id} className="mb-link" onClick={() => press(team, item, b)}>{b.label}{b.id === "hint" && " ›"}</TextAction>)}
        </div>
      </div>
    );
  // Paper "Menu bar and notifications": every agent that needs you is in the red card, with its answers as keys.
  return (
    <div className="mb-ask">
      <Face team={team} role={item.role} state={item.state} />
      <div className="mb-ask-body">
        {item.state === "asking" ? <div><Code>{item.role}</Code> asks: “{item.text}”</div>
          : <div><Code>{item.role}</Code> {item.says}</div>}
        {keys}
      </div>
    </div>
  );
}

function Team({ team, press }: { team: MenuTeam; press: Press }) {
  const away = team.where !== "This Mac";
  if (!team.need) {
    return (
      <div className="mb-line-row mb-soft">
        <Code>{team.name}</Code>{away && <> on <Code>{team.where}</Code></>}: {team.review ? `${team.review} change${team.review === 1 ? "" : "s"} to review` : "all quiet"}
      </div>
    );
  }
  return (
    <>
      <div className="mb-head">
        <Code>{team.name}</Code>
        <span className="mb-mute mb-grow">{team.where}</span>
        <span className="mb-need">{team.need} need{team.need === 1 ? "s" : ""} you</span>
      </div>
      {team.items.map((i) => <Item key={i.role} team={team.name} item={i} press={press} />)}
    </>
  );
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
        Scheduled runs wait until you open Assieme again.
      </p>
    </>
  );
}

/** The panel under the menu bar icon (Paper "Menu bar and notifications"). */
export default function MenuBar({ pollMs = 5000 }: { pollMs?: number }) {
  const [m, setM] = useState<MenuState | null>(null);
  const [note, setNote] = useState("");
  const [off, setOff] = useState(false);
  const [muted, setMuted] = useState(false);
  const [fixes, setFixes] = useState<ActivityRow[]>([]);
  const [machines, setMachines] = useState<MachineTeams[]>([]);
  const [quitting, setQuitting] = useState<string[] | null>(null);
  const [starting, setStarting] = useState(false);
  const [stopping, setStopping] = useState(false);
  const panel = useRef<HTMLDivElement>(null);

  const refresh = useCallback(() => {
    menuState().then((got) => { setM(got); setOff(false); }).catch(() => setOff(true));
    notificationsOff().then(setMuted).catch(() => {});
    activityList(null, "auto").then((r) => setFixes(r.rows)).catch(() => {});
    teamsByMachine().then((r) => setMachines(r.machines)).catch(() => {});
  }, []);

  useEffect(() => {
    document.documentElement.classList.add("menu-window");
    refresh();
    const stop = onMenuOpened(() => { setNote(""); setQuitting(null); refresh(); }); // a sheet left up when the panel hid
    const pushed = onMenuState((got) => { if (got) { setM(got); setOff(false); } });
    const t = setInterval(() => { if (document.hasFocus()) refresh(); }, pollMs);
    return () => { clearInterval(t); void stop.then((f) => f()); void pushed.then((f) => f()); };
  }, [pollMs, refresh]);

  useLayoutEffect(() => {
    if (panel.current && !quitting) void menuFit(panel.current.scrollHeight).catch(() => {});
  });

  const press: Press = async (team, item, b) => {
    if (b.kind === "reply" || !item.fix) return windowOpen({ team, role: item.role, view: "terminals" });
    setNote("");
    try {
      const r = await paneAct({ team, role: item.role, fix: item.fix, button: b.id });
      if (!r.ok) setNote(r.detail);
    } catch (e) {
      setNote(e instanceof Error ? e.message : String(e));
    }
    refresh();
  };

  const pause = async (run: () => Promise<MenuState>) => {
    try { setM(await run()); } catch { setOff(true); }
  };

  const startService = async () => {
    setStarting(true);
    try { await serviceInstall(); refresh(); } catch (e) { setNote(e instanceof Error ? e.message : String(e)); }
    setStarting(false);
  };

  /** Quit Assieme…: asks first while agents run on this Mac, because quitting then stops them. */
  const quit = async () => {
    try {
      const agents = await quitCheck();
      if (!agents.length) return await quitApp(true); // nothing to keep running: the service stops too
      await quitSheet(true);
      setQuitting(agents);
    } catch (e) {
      setNote(e instanceof Error ? e.message : String(e));
    }
  };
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
    try { await quitApp(true); } catch (e) { setStopping(false); keepRunning(); setNote(e instanceof Error ? e.message : String(e)); }
  };
  // Escape closes the panel, like any menu; with the quit sheet open it closes the sheet first.
  useEffect(() => {
    if (quitting) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") void menuHide().catch(() => {}); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quitting]);
  useEffect(() => {
    if (!quitting) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !stopping) keepRunning(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [quitting, stopping]);

  const day = new Date().toLocaleDateString("sv"); // yyyy-mm-dd, as Activity's rows carry it
  const fixed = m ? fixes.filter((r) => r.day === day && r.outcome === "fixed").length : null;
  const needing = new Set((m?.teams ?? []).flatMap((t) => t.items.map((i) => `${t.name}|${i.role}`)));
  const checking = fixes.filter((r) => r.outcome === "checking" && r.agent && !needing.has(`${r.team}|${r.agent}`));
  const known = new Set((m?.teams ?? []).map((t) => t.name));
  const elsewhere = machines.filter((x) => x.machine !== null && x.reachable).flatMap((x) => x.teams.filter((t) => t.running && !known.has(t.name)).map((t) => ({ ...t, label: x.label })));
  const line = m && today(m, fixed);
  const busy = !!m && (m.teams.length > 0 || elsewhere.length > 0);

  if (quitting)
    return (
      <div ref={panel}>
        <Sheet title="Stop agents and quit?" onClose={keepRunning}
          actions={<><Key disabled={stopping} onClick={() => void stopAndQuit()}>Stop agents and quit</Key><Key kind="primary" disabled={stopping} onClick={keepRunning}>Don’t quit</Key></>}>
          <div className="mb-quit"><QuitText agents={quitting} teams={m?.teams ?? []} /></div>
        </Sheet>
      </div>
    );

  return (
    <div className="mb-panel" ref={panel}>
      {off && (
        <div className="mb-row">
          <span className="mb-grow mb-service">Assieme’s background service isn’t running.</span>
          <Key size="sm" disabled={starting} onClick={() => void startService()}>Start the service</Key>
        </div>
      )}
      {m && !busy && <div className="mb-line-row mb-soft">No team is running</div>}
      {m && m.teams.filter((t) => t.need).map((t) => <Team key={t.name} team={t} press={press} />)}
      {checking.map((r) => (
        <div className="mb-row" key={r.id ?? r.agent}>
          {r.team && <Face team={r.team} role={r.agent!} state="checking" />}
          <span className="mb-grow mb-soft"><Code>{r.agent}</Code> <span className="mb-assieme">◌ Assieme is checking</span></span>
        </div>
      ))}
      {m && m.teams.some((t) => t.need) && (m.teams.some((t) => !t.need) || elsewhere.length > 0 || checking.length > 0) && <div className="mb-line" />}
      {m && m.teams.filter((t) => !t.need).map((t) => <Team key={t.name} team={t} press={press} />)}
      {elsewhere.map((t) => (
        <div className="mb-line-row mb-soft" key={t.name}>
          <Code>{t.name}</Code> on <Code>{t.label}</Code>: {t.agents} agent{t.agents === 1 ? "" : "s"} working
        </div>
      ))}
      {note && <div className="mb-row mb-note" role="alert">{note}</div>}
      {busy && <div className="mb-line" />}
      {!off && muted && (
        <div className="mb-row">
          <span className="mb-grow mb-note">Mac notifications are off for Assieme.</span>
          <Key size="sm" onClick={() => void notificationSettingsOpen()}>Turn on</Key>
        </div>
      )}
      {(off || (m && !busy)) && <div className="mb-line" />}
      <button type="button" className="mb-item" onClick={() => void windowOpen()}>Open Assieme</button>
      {m?.paused_until
        ? <div className="mb-item mb-paused-line">Paused until {m.paused_until}.<TextAction className="mb-resume" onClick={() => void pause(notificationsResume)}>Resume</TextAction></div>
        : <button type="button" className={`mb-item${off ? " mb-mute" : ""}`} disabled={!m} onClick={() => void pause(notificationsPause)}>Pause notifications for 1 hour</button>}
      {line && <div className="mb-foot">{line}</div>}
      <div className="mb-line" />
      <button type="button" className="mb-item" onClick={() => void quit()}>Quit Assieme…</button>
    </div>
  );
}
