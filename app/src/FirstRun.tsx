import { useEffect, useRef, useState } from "react";
import { serviceInstalling, snapshot, type Snapshot, type TeamDraft } from "./bridge";
import { installedOf } from "./kinds";
import BringOver from "./BringOver";
import NewTeam from "./NewTeam";
import ServiceScreen from "./ServiceScreen";
import SetupPages from "./SetupPages";
import { fadeOut } from "./setupFade";
import { useQueuedPoll } from "./usePoll";
import "./Setup.css";

/** First run: the service screens while the background service isn't up, then the setup pages (Welcome, Ready check), then New team from the Task page on. It also keeps the one snapshot poll the shell reuses.
 *  onSnapshot: the shell reuses this poll for its team list (one snapshot poll for the whole app). */
export default function FirstRun({ pollMs = 5000, onSnapshot, onOpenTeam, onLeave, onCovering, onDailyLimit, settingsOpen, shown = true, justStarted = null }: {
  pollMs?: number;
  /** false while the shell keeps this screen mounted behind another one: the poll goes on, the pages are not drawn. */
  shown?: boolean;
  onSnapshot?: (s: Snapshot) => void;
  onOpenTeam?: (team: string) => void;
  /** Cancel on any setup page: leaves setup for the window without saying setup is done. */
  onLeave?: () => void;
  /** True while the setup pages cover the window: the shell's Settings strip behind them is then inert. */
  onCovering?: (covering: boolean) => void;
  onDailyLimit?: () => void;
  settingsOpen?: boolean;
  /** A team whose start was just answered: asked for at once, not at the next poll. */
  justStarted?: string | null;
}) {
  const [snap, setSnap] = useState<Snapshot | null>(null);
  const [offline, setOffline] = useState(false);
  // The service is still being installed (the app moved or updated): that is not a fault to offer a fix for.
  const [readying, setReadying] = useState(false);
  // Once Ready check says Continue, New team takes over from the Task page. It stays until it closes or Start finishes:
  // signing in to an agent mid-setup lists a new agent in the next snapshot, which must not lose the person's answers.
  const [ready, setReady] = useState(false);
  const [back, setBack] = useState(false); // New team was closed: Ready check, not Welcome, is where the person returns
  // Moving from another tool: the import page, then New team filled in from what was picked.
  const [importing, setImporting] = useState(false);
  const [imported, setImported] = useState<TeamDraft | null>(null);
  // Show first run again starts at Welcome, not where an earlier setup was left.
  useEffect(() => {
    if (shown) { setReady(false); setBack(false); setImported(null); setImporting(false); }
  }, [shown]);
  // Cancel on Task or Team and start leaves for the empty main window (Paper A2); a team that started opens itself.
  const started = useRef(false);
  const close = () => {
    setReady(false); setBack(true); setImported(null);
    if (!started.current) onLeave?.();
    started.current = false;
  };
  const report = useRef(onSnapshot);
  report.current = onSnapshot;

  const misses = useRef(0);
  const pollNow = useQueuedPoll(async (live) => {
    try {
      const s = await snapshot();
      if (live()) {
        setSnap(s);
        report.current?.(s);
        setOffline(false);
        setReadying(false);
        misses.current = 0;
      }
    } catch {
      const installing = await serviceInstalling().catch(() => false);
      if (!live()) return;
      setReadying(installing);
      if (installing) misses.current = 0;
      // A first miss retries once on its own before the screen says the service can't be reached.
      else if (misses.current++ === 0) return Math.min(pollMs, 1000);
      else setOffline(true);
    }
  }, pollMs, []);
  useEffect(() => { if (justStarted) pollNow(); }, [justStarted, pollNow]);

  const covering = shown && !!snap && !offline;
  const covers = useRef(onCovering);
  covers.current = onCovering;
  useEffect(() => { covers.current?.(covering); }, [covering]);

  const stage = readying ? <ServiceScreen phase="starting" /> : offline ? <ServiceScreen phase="stopped" /> : null;
  if (!snap) return stage ?? <div className="setup" aria-busy="true" />; // else the first answer is on its way
  const clis = installedOf(snap.clis);
  // The pages stay mounted while another tab shows, so a notification click or Settings loses no answers.
  return (
    <div className="setup-keep" hidden={!shown}>
      {/* The evening colours, for the setup pages and not for the service screens. */}
      <div className="evening">{ready || imported ? (
        <NewTeam key={imported?.id ?? "new"} clis={clis} draft={imported}
          onBack={() => { setReady(false); setBack(true); setImported(null); }}
          onClose={close} onDailyLimit={onDailyLimit} settingsOpen={settingsOpen} limits={snap?.limits} onStarted={(t) => { started.current = true; onOpenTeam?.(t); }} />
      ) : (
        <SetupPages initial={back ? "ready" : "welcome"} active={shown} onReady={() => setReady(true)}
          onCancel={onLeave && (() => { fadeOut("cancel"); onLeave(); })} onBringOver={() => setImporting(true)} />
      )}
      {importing && (
        <BringOver onClose={() => setImporting(false)} onImported={(d) => { setImporting(false); setImported(d); }} />
      )}</div>
      {shown && stage && <div className="service-over">{stage}</div>}
    </div>
  );
}
