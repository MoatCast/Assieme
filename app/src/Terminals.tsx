import { useEffect, useRef, useState, type CSSProperties } from "react";
import { answerUndo, fixStop, openLink, paneAct, reviewWaiting, teamView, type ActivityRow, type HeldAnswer, type Pane, type PaneButton, type ReviewWaiting, type TeamView } from "./bridge";
import { errorText } from "./format";
import { HeldLine } from "./MessageWaiting";
import { host, usePreviews } from "./Preview";
import Offline, { brainGone } from "./Offline";
import { Dismiss, faced, takesDigits, useSettling, WriteReply } from "./FixButtons";
import Terminal from "./Terminal";
import "./Terminals.css";
import "./WindowPanels.css";
import { AnswerKeys, AssiemeBadge, Key, Notice, Spinner, TextAction } from "./ui";
import { usePoll } from "./usePoll";

// idle says only that it isn't working: an agent waiting for work, or one stopped at a screen, isn't done
const STATE: Record<Pane["state"], string> = {
  asking: "asking you", stuck: "seems stuck", waiting: "work waiting", working: "working", "at-limit": "waiting for a limit", idle: "idle", exited: "exited",
};

const changes = (n: number) => `${n} change${n === 1 ? "" : "s"}`;
/** Paper tile header time: "12 min", "now". */
const since = (s: number | null) => (s === null ? "" : s < 60 ? "now" : s < 3600 ? `${Math.floor(s / 60)} min` : `${Math.floor(s / 3600)} h`);
const clock = (s: number) => new Date(Date.now() - s * 1000).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
const needsYou = (p: Pane) => p.state === "asking" || p.state === "stuck";

/** All terminals: every agent of one Assieme team, live, with what needs you on its tile. A tile selects its agent. */
export default function Terminals({ team, first = null, pollMs = 3000, onReview, onSelect, checking = {} }: {
  team: string;
  /** What the window already knows of the team, shown until this view's own answer. */
  first?: TeamView | null;
  pollMs?: number;
  onReview: (team: string, role: string) => void;
  /** Selects the agent in the list: its panel takes typing. */
  onSelect: (role: string) => void;
  /** The fix Assieme is checking, by agent. */
  checking?: Record<string, ActivityRow>;
}) {
  const [waiting, setWaiting] = useState<ReviewWaiting[]>([]);
  const [view, setView] = useState<TeamView | null>(first);
  const [pending, setPending] = useState<string | null>(null);
  const [notes, setNotes] = useState<Record<string, string>>({});
  const [pressed, setPressed] = useState<Set<string>>(new Set()); // fix ids already acted on: no second send
  const [waits, setWaits] = useState<Set<string>>(new Set()); // those whose message waits for the person's unsent text
  const [offline, setOffline] = useState(false);
  const [held, setHeld] = useState<HeldAnswer | null>(null); // an answer sent, still takeable back
  const refresh = useRef<() => void>(() => {});
  const pv = usePreviews(pollMs, onReview);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let busy = false;
    const poll = async () => {
      if (busy) return;
      busy = true;
      clearTimeout(timer);
      try {
        const v = await teamView(team);
        if (!stopped) {
          setView(v);
          setOffline(false);
        }
      } catch (e) {
        if (!stopped) setOffline(brainGone(e));
      }
      busy = false;
      if (!stopped) timer = setTimeout(poll, pollMs);
    };
    refresh.current = () => void poll();
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [team, pollMs]);

  usePoll(async (live) => {
    try {
      const w = await reviewWaiting();
      if (live()) setWaiting(w);
    } catch {
      // the view's own poll shows "Reconnecting…"
    }
  }, pollMs, []);

  // A note is about what the agent was doing then: a new state or question ends it, as it would hide finished work.
  const was = useRef<Record<string, string>>({});
  useEffect(() => {
    const now = Object.fromEntries((view?.panes ?? []).map((p) => [p.role, `${p.state}/${p.fix?.id ?? ""}`]));
    const before = was.current;
    was.current = now;
    setNotes((n) => (Object.keys(n).some((role) => before[role] !== now[role])
      ? Object.fromEntries(Object.entries(n).filter(([role]) => before[role] === now[role])) : n));
  }, [view]);

  // Digits answer the first tile that asks; two tiles must not both take "1".
  const asksFirst = view?.panes.find((p) => needsYou(p) && !(p.state === "stuck" && checking[p.role]) && takesDigits(p.fix));
  const keyed = asksFirst?.role;
  const settling = useSettling(asksFirst ? faced(asksFirst) : "");

  // Paper "Main window: no team running": the same list Window shows when no team is open.
  const waitingList = waiting.length > 0 && (
    <section className="panel-start-review waiting" aria-label="Ready to review from stopped teams">
      <h3>Ready to review from stopped teams</h3>
      {waiting.map((w) => (
        <div className="panel-start-row" key={`${w.team}/${w.role}`}>
          <span className="grow"><code>{w.role}</code><small>{`${w.team}, ${changes(w.ahead)}`}</small></span>
          <TextAction onClick={() => onReview(w.team, w.role)}>Review ›</TextAction>
        </div>
      ))}
    </section>
  );
  if (!view) return <div className="terminals">{offline && <Offline team />}</div>;
  if (!view.panes.length)
    return (
      <div className="terminals empty">
        <p>These agents aren’t in terminals Assieme can reach.</p>
        {waitingList}
      </div>
    );

  const answeredFix = (p: Pane) => !!p.fix && pressed.has(p.fix.id) && !p.fix.failed; // one that never arrived can be given again
  const press = async (p: Pane, b: PaneButton) => {
    if (b.kind === "reply") return onSelect(p.role);
    if (!p.fix || answeredFix(p)) return;
    const fix = p.fix.id;
    setPending(p.role);
    try {
      const r = await paneAct({ team, role: p.role, fix, button: b.id });
      setNotes((n) => ({ ...n, [p.role]: r.ok ? "" : r.detail }));
      if (r.ok) setPressed((s) => new Set(s).add(fix));
      if (r.ok && r.held) setHeld(r.held);
      if (r.waiting) setWaits((s) => new Set(s).add(fix));
      refresh.current();
    } catch (e) {
      setNotes((n) => ({ ...n, [p.role]: errorText(e) }));
    } finally {
      setPending(null);
    }
  };

  /** Finished work: the agent isn't busy, and nothing more pressing is on its pane. */
  const ready = (p: Pane) =>
    !p.fix && !notes[p.role] && p.state !== "working" && !needsYou(p)
      ? waiting.find((w) => w.team === team && w.role === p.role) : undefined;

  const stopFix = async (role: string) => {
    try {
      const r = await fixStop(team, role);
      setNotes((n) => ({ ...n, [role]: r.ok ? "" : r.detail }));
      refresh.current();
    } catch (e) {
      setNotes((n) => ({ ...n, [role]: errorText(e) }));
    }
  };

  const undo = async () => {
    const h = held;
    setHeld(null);
    if (!h) return;
    try {
      const r = await answerUndo(h.id);
      if (!r.ok) setNotes((n) => ({ ...n, [h.role]: r.detail }));
    } catch (e) {
      setNotes((n) => ({ ...n, [h.role]: errorText(e) }));
    }
    refresh.current();
  };

  /** Finished work, and its preview, in the foot of a tile. */
  const finished = (p: Pane, w: ReviewWaiting | undefined, pr: ReturnType<typeof pv.of>) => (
    <div className="foot">
      <span className={`foot-text${pr?.state === "failed" ? " bad" : ""}`}>
        {!pr ? changes(w!.ahead)
          : pr.state === "running" ? <span className="mono">{host(pr)}</span>
          : pr.state === "failed" ? "The preview didn't start" : "Starting the preview…"}
      </span>
      {!pr && <TextAction disabled={pv.busy} onClick={() => pv.start(team, p.role)}>Preview</TextAction>}
      {pr && pr.state !== "failed" && <TextAction disabled={pv.busy} onClick={() => pv.stop(team, p.role)}>Stop</TextAction>}
      {pr?.state === "running" && <Key size="sm" onClick={() => pr.url && openLink(pr.url)}>Open preview</Key>}
      {pr?.state === "failed" && <Key size="sm" onClick={() => onReview(team, p.role)}>See why</Key>}
      {w && <Key size="sm" onClick={() => onReview(team, p.role)}>Review changes</Key>}
    </div>
  );

  const card = (p: Pane) => {
    const fixing = p.state === "stuck" ? checking[p.role] : undefined;
    const needs = needsYou(p) && !fixing;
    const w = ready(p);
    const pr = pv.of(team, p.role);
    const answers = p.fix && !fixing ? p.fix.buttons.filter((b) => b.kind !== "reply") : [];
    const reply = p.fix && !fixing && p.fix.buttons.some((b) => b.kind === "reply");
    const done = answeredFix(p);
    const line = notes[p.role] || (p.fix ? p.fix.failed ?? "" : p.state === "working" ? "" : p.detail); // a working one has it in its header
    const words = w && !pr ? `${changes(w.ahead)} to review` : p.state === "working" ? p.detail || "Working" : p.settling ? "stopped" : STATE[p.state];
    const time = p.state === "exited" ? "" : p.state === "idle" && p.dismissed ? "Question dismissed" : p.state === "idle" && p.since_s !== null ? `${p.settling ? "Stopped" : "Finished"} ${clock(p.since_s)}` : since(p.since_s);
    return (
      <div key={p.role} data-testid={`pane-${p.role}`}
        className={`pane state-${p.state}${needs ? " needs" : ""}${fixing ? " assieme" : ""}`}>
        <div className="pane-head" onClick={() => onSelect(p.role)}>
          {needs && <span className="dot" aria-hidden="true" />}
          <button type="button" className="pane-name">{p.role}</button>
          {fixing ? <><span className="pane-state" /><AssiemeBadge /><span className="pane-time">Assieme is helping it</span></>
            : <><span className="pane-state">{words}</span><span className="pane-time">{time}</span></>}
        </div>
        <div className="pane-screen">
          <Terminal session={p.session ?? "assieme"} address={p.address} typing={false} />
        </div>
        {fixing && (
          <div className="foot assieme-foot">
            <span>Started at {fixing.at}</span>
            <b className="checking"><Spinner label={null} /> Checking</b>
            <span aria-hidden="true">·</span>
            <TextAction onClick={() => void stopFix(p.role)}>Stop the fix</TextAction>
            {notes[p.role] && <span className="foot-text bad">{notes[p.role]}</span>}
          </div>
        )}
        {!fixing && (answers.length > 0 || reply) && (
          <div className="foot">
            {answers.length > 0 && (
              <AnswerKeys answers={answers.map((b) => b.label)} ask={p.fix?.ask} keys={p.role === keyed} disabled={pending === p.role || done || (p.role === keyed && settling)}
                onAnswer={(i) => void press(p, answers[i])} />
            )}
            {reply && <WriteReply icon={answers.length > 0} onClick={() => onSelect(p.role)} />}
            <Dismiss team={team} pane={p} disabled={pending === p.role || done} onChanged={() => refresh.current()} onNote={(note) => setNotes((n) => ({ ...n, [p.role]: note }))} />
            {line && <span className="foot-text bad">{line}</span>}
            {p.fix && waits.has(p.fix.id) && <HeldLine />}
          </div>
        )}
        {!fixing && !answers.length && !reply && !(w || pr) && line && <div className="foot"><span className="foot-text">{line}</span></div>}
        {!fixing && !answers.length && !reply && (w || pr) && finished(p, w, pr)}
      </div>
    );
  };

  return (
    <div className="terminals">
      {offline && <Offline team />}
      <div className="grid" style={{ "--tile-columns": Math.min(view.panes.length, 3) } as CSSProperties}>{view.panes.map((p) => card(p))}</div>
      {pv.sheet}
      {held && (
        <Notice ms={5000} onDone={() => setHeld(null)}
          action={<TextAction size="sm" onClick={() => { void undo(); setHeld(null); }}>Undo</TextAction>}>
          Sent to <span className="mono">{held.role}</span> at {held.at}: “{held.text}”
        </Notice>
      )}
    </div>
  );
}
