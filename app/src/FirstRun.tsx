import { useEffect, useRef, useState } from "react";
import { serviceInstalling, snapshot, type Snapshot, type TeamDraft } from "./bridge";
import { installedOf } from "./kinds";
import BringOver from "./BringOver";
import NewTeam from "./NewTeam";
import ServiceScreen from "./ServiceScreen";
import SetupPages from "./SetupPages";
import { TextAction } from "./ui";
import "./Setup.css";

/** First run: the service screens while the background service isn't up, then the setup pages (Welcome, Why Assieme,
 *  Ready check), then New team from the Task page on. It also keeps the one snapshot poll the shell reuses.
 *  onSnapshot: the shell reuses this poll for its team list (one snapshot poll for the whole app). */
export default function FirstRun({ pollMs = 5000, onSnapshot, onOpenTeam, onLeave, onOpenSettings, onCovering, shown = true }: {
  pollMs?: number;
  /** false while the shell keeps this screen mounted behind another one: the poll goes on, the pages are not drawn. */
  shown?: boolean;
  onSnapshot?: (s: Snapshot) => void;
  onOpenTeam?: () => void;
  /** Cancel on Ready check: leaves setup for the window without saying setup is done. */
  onLeave?: () => void;
  onOpenSettings?: (section: string) => void;
  /** True while the setup pages cover the window: the shell's Settings strip behind them is then inert. */
  onCovering?: (covering: boolean) => void;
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
  const report = useRef(onSnapshot);
  report.current = onSnapshot;

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let misses = 0;
    // One call at a time: the next poll is scheduled only after this one answers.
    const poll = async () => {
      let next = pollMs;
      try {
        const s = await snapshot();
        if (!stopped) {
          setSnap(s);
          report.current?.(s);
          setOffline(false);
          setReadying(false);
          misses = 0;
        }
      } catch {
        const installing = await serviceInstalling().catch(() => false);
        if (stopped) return;
        setReadying(installing);
        if (installing) misses = 0;
        // A first miss retries once on its own before the screen says the service can't be reached.
        else if (misses++ === 0) next = Math.min(pollMs, 1000);
        else setOffline(true);
      }
      if (!stopped) timer = setTimeout(poll, next);
    };
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [pollMs]);

  const covering = shown && !!snap && !offline;
  const covers = useRef(onCovering);
  covers.current = onCovering;
  useEffect(() => { covers.current?.(covering); }, [covering]);

  const privacy = onOpenSettings ? (
    <TextAction onClick={() => onOpenSettings("privacy")}>Settings › Privacy</TextAction>
  ) : "Settings › Privacy";

  const stage = readying ? <ServiceScreen phase="starting" /> : offline ? <ServiceScreen phase="stopped" /> : null;
  if (!snap) return stage ?? <div className="setup" aria-busy="true" />; // else the first answer is on its way
  const clis = installedOf(snap.clis);
  // The pages stay mounted while another tab shows, so a notification click or Settings loses no answers.
  return (
    <div className="setup-keep" hidden={!shown}>
      {ready || imported ? (
        <NewTeam key={imported?.id ?? "new"} clis={clis} draft={imported}
          onBack={() => { setReady(false); setBack(true); setImported(null); }}
          onClose={() => { setReady(false); setBack(true); setImported(null); }} onStarted={onOpenTeam} />
      ) : (
        <SetupPages initial={back ? "ready" : "welcome"} active={shown} onReady={() => setReady(true)}
          onCancel={onLeave} onBringOver={() => setImporting(true)} privacy={privacy} />
      )}
      {importing && (
        <BringOver onClose={() => setImporting(false)} onImported={(d) => { setImporting(false); setImported(d); }} />
      )}
      {shown && stage && <div className="service-over">{stage}</div>}
    </div>
  );
}
