import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  confirmStopAndQuit, menuFit, menuState, notificationSettingsOpen, notificationsOff, notificationsPause, notificationsResume, onMenuOpened, onMenuState,
  paneAct, quitApp, quitCheck, windowOpen,
  type MenuButton, type MenuItem, type MenuState, type MenuTeam,
} from "./bridge";
import { ago } from "./Terminals";
import { tokens } from "./listModel";
import "./tokens.css";
import "./MenuBar.css";
import { AgentFace } from "./band";
import PlanBars from "./PlanBars";

const OPEN: MenuButton = { id: "open", label: "Open", kind: "reply" };

function Item({ team, item, press }: { team: string; item: MenuItem; press: (t: string, i: MenuItem, b: MenuButton) => void }) {
  const buttons = item.buttons.length ? item.buttons : [OPEN]; // an agent Assieme can only watch: you can still go and look
  if (item.state === "asking") {
    return (
      <div className="mb-ask">
        <div className="mb-ask-text">
          <AgentFace team={team} role={item.role} state={item.state} noDot /> <span className="mb-role">{item.role}</span> <span className="mb-says">asks:</span> “{item.text}”
        </div>
        <div className="mb-buttons">
          {buttons.map((b, i) => (
            <button key={b.id} type="button" className={i === 0 ? "mb-pill on" : "mb-pill"} onClick={() => press(team, item, b)}>{b.label}</button>
          ))}
        </div>
      </div>
    );
  }
  return (
    <div className="mb-row">
      <AgentFace team={team} role={item.role} state={item.state} />
      <span className="mb-grow"><span className="mb-role">{item.role}</span><span className="mb-says"> {[item.says, ago(item.since_s)].filter(Boolean).join(" · ")}</span></span>
      <button type="button" className="mb-text" onClick={() => press(team, item, buttons[0])}>{buttons[0].label}</button>
    </div>
  );
}

function Team({ team, press }: { team: MenuTeam; press: (t: string, i: MenuItem, b: MenuButton) => void }) {
  if (!team.need) {
    return (
      <div className="mb-row quiet">
        <span className="mb-dot" />
        <span className="mb-grow mb-mute"><span className="mb-name">{team.name}</span> · all quiet</span>
      </div>
    );
  }
  return (
    <>
      <div className="mb-head">
        <span className="mb-title">{team.name}</span>
        <span className="mb-mute">· {team.where}</span>
        <span className="mb-grow" />
        <span className="mb-need">{team.need} need{team.need === 1 ? "s" : ""} you</span>
      </div>
      {team.items.map((i) => <Item key={i.role} team={team.name} item={i} press={press} />)}
    </>
  );
}

function today(m: MenuState) {
  const fixes = m.auto_fixes === 1 ? "1 fix runs automatically" : m.auto_fixes ? `${m.auto_fixes} fixes run automatically` : "";
  const spend = m.spend_tokens === null ? "" : m.spend_tokens ? `Today: ${tokens(m.spend_tokens)} tokens` : "No tokens used yet today";
  return [spend, fixes].filter(Boolean).join(" · ");
}

const and = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);

/** What Quit Assieme… asks while agents run (Paper "v3 — Menu bar: quitting while agents run"). `agents`: each one's team. */
export function quitQuestion(agents: string[], teams: MenuTeam[]): string {
  const n = agents.length;
  const here = `${n === 1 ? "1 agent" : `${n} agents`} in ${and([...new Set(agents)])} ${n === 1 ? "is" : "are"} running on this Mac.`;
  const away = teams.filter((t) => t.where !== "This Mac").map((t) => `${t.name} keeps running on ${t.where}.`);
  return [`${here} Quitting stops them and Assieme’s background service. Their work stays on their branches.`, ...away].join("\n\n");
}

/** Quit Assieme…: asks first while agents run on this Mac, because quitting then stops them. */
async function quitAssieme(teams: MenuTeam[]) {
  const agents = await quitCheck();
  if (!agents.length) return quitApp(false);
  if (await confirmStopAndQuit(quitQuestion(agents, teams))) await quitApp(true);
}

/** The panel under the menu bar icon (Paper "v2 — Menu bar and notifications"). */
export default function MenuBar({ pollMs = 5000 }: { pollMs?: number }) {
  const [m, setM] = useState<MenuState | null>(null);
  const [note, setNote] = useState("");
  const [off, setOff] = useState(false);
  const [muted, setMuted] = useState(false);
  const panel = useRef<HTMLDivElement>(null);

  const refresh = useCallback(() => {
    menuState().then((got) => { setM(got); setOff(false); }).catch(() => setOff(true));
    notificationsOff().then(setMuted).catch(() => {});
  }, []);

  useEffect(() => {
    document.documentElement.classList.add("menu-window");
    refresh();
    const stop = onMenuOpened(() => { setNote(""); refresh(); });
    const pushed = onMenuState((got) => { if (got) { setM(got); setOff(false); } });
    const t = setInterval(() => { if (document.hasFocus()) refresh(); }, pollMs);
    return () => { clearInterval(t); void stop.then((f) => f()); void pushed.then((f) => f()); };
  }, [pollMs, refresh]);

  useLayoutEffect(() => {
    if (panel.current) void menuFit(panel.current.scrollHeight).catch(() => {});
  });

  const press = async (team: string, item: MenuItem, b: MenuButton) => {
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

  const line = m && today(m);
  return (
    <div className="mb-panel" ref={panel}>
      {off && <div className="mb-row mb-mute">Assieme’s background service isn’t answering. Open Assieme to fix it.</div>}
      {m && !m.teams.length && <div className="mb-row mb-mute">No teams running.</div>}
      {m && m.teams.filter((t) => t.need).map((t) => <Team key={t.name} team={t} press={press} />)}
      {m && m.count > 0 && m.teams.some((t) => !t.need) && <div className="mb-line" />}
      {m && m.teams.filter((t) => !t.need).map((t) => <Team key={t.name} team={t} press={press} />)}
      {note && <div className="mb-row mb-note" role="alert">{note}</div>}
      {m && m.teams.length > 0 && <div className="mb-line" />}
      {muted && (
        <div className="mb-row">
          <span className="mb-grow mb-note">Mac notifications are off for Assieme.</span>
          <button type="button" className="mb-text" onClick={() => void notificationSettingsOpen()}>Turn on</button>
        </div>
      )}
      <button type="button" className="mb-item" onClick={() => void windowOpen()}>Open Assieme</button>
      {m?.paused_until
        ? <button type="button" className="mb-item" onClick={() => void pause(notificationsResume)}>Paused until {m.paused_until} · Resume</button>
        : <button type="button" className="mb-item" disabled={!m} onClick={() => void pause(notificationsPause)}>Pause notifications for 1 hour</button>}
      {m?.limits && <div className="mb-limits"><PlanBars limits={m.limits} /></div>}
      {line && <div className="mb-foot">{line}</div>}
      <div className="mb-line" />
      <button type="button" className="mb-item" onClick={() => void quitAssieme(m?.teams ?? []).catch((e) => setNote(String(e)))}>Quit Assieme…</button>
    </div>
  );
}
