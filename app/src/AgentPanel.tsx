// The panel for one agent (Paper "Main window": agent selected (A), Assieme fixing an agent, paused after a fix that
// didn't work, finished agent with preview running, failed start, agent started outside Assieme, action results): its
// card, its live terminal, what it did and what Assieme did.
import { asked, isAnswered, type Answer } from "./answers";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { agentBringIn, agentDetail, agentRemove, agentRestart, agentSignin, agentWork, answerUndo, openLink, queueStartNow, signinOutcome, teamBringBack,
  type ActivityRow, type AgentDetail as Detail, type AgentWork, type CutOffTeam, type HeldAnswer, type Limit, type MergeResult, type Pane, type Queued, type ReviewWaiting, type SigninOutcome, type WaitFor } from "./bridge";
import AgentDetail, { Recent } from "./AgentDetail";
import { AgentPanelMenu, stoppedNote } from "./AgentPanelMenu";
import FinishedCard, { type ReviewQueue } from "./FinishedCard";
import { useUnsent, type Reply, type Sent } from "./FixButtons";
import { HeldLine, MessageWaiting, type Delivery } from "./MessageWaiting";
import { NeedsCard, ReturnCard, UsageCard } from "./NeedsCards";
import FixRow from "./FixRow";
import { startsOnce } from "./listModel";
import { guessSeat, useBand } from "./band";
import Musician from "./Musician";
import { kindName } from "./kinds";
import { host, usePreviews } from "./Preview";
import Terminal from "./Terminal";
import { CheckRow, IconButton, InlineNote, Key, Notice, PanelHeader, QuestionCard, Sheet, StatusMark, TerminalFrame, TextAction, withCode } from "./ui";
import "./AgentPanel.css";
import mark16 from "./assets/topbar-16-ivory.png";
import mark32 from "./assets/topbar-32-ivory.png";
import { clock, errorText } from "./format";
import { useKept } from "./useKept";
import { usePoll } from "./usePoll";

/** Sign in for a failed start (Paper "action results": Sign in to Codex). It starts by itself once signed in. */
function SignIn({ team, pane, onChanged }: { team: string; pane: Pane; onChanged: () => void }) {
  const [address, setAddress] = useState<string | null>(null);
  const [out, setOut] = useState<SigninOutcome | null>(null);
  const [error, setError] = useState("");
  const kind = kindName(pane.agent);
  const start = async () => {
    setError("");
    setOut(null);
    try {
      setAddress((await agentSignin(team, pane.role)).address);
    } catch (e) {
      setError(errorText(e));
    }
  };
  usePoll(async (live) => {
    try {
      const got = await signinOutcome(pane.agent, address!);
      if (!live()) return;
      setOut(got);
      if (got.state === "waiting") return;
      onChanged();
    } catch (e) {
      if (live()) setError(errorText(e));
    }
    return false;
  }, 2000, [address, pane.agent, onChanged], !!address);

  if (!address && !error) return <Key kind="primary" onClick={() => void start()}>Sign in to {kind}</Key>;
  const again = <TextAction onClick={() => void start()}>Try again</TextAction>;
  return (
    <div className="card-result">
      {error ? <CheckRow state="failed">{error} {again}</CheckRow>
        : !out || out.state === "waiting"
          ? <CheckRow state="pending">Waiting for you to finish in the browser. <TextAction onClick={() => void start()}>Open the sign-in page again</TextAction></CheckRow>
        : out.state === "signed_in" ? <CheckRow state="done">Signed in. <code>{pane.role}</code> is starting</CheckRow>
        : out.state === "timed_out" ? <CheckRow state="failed">No sign-in after 5 min. {again}</CheckRow>
        : out.state === "cancelled" ? <CheckRow state="failed">Sign-in was cancelled. {again}</CheckRow>
        : out.state === "no_plan" ? <CheckRow state="failed">This account’s plan doesn’t include {kind}. <TextAction onClick={() => void start()}>Use another account</TextAction></CheckRow>
        : <CheckRow state="failed">{out.detail || "Sign-in didn’t work."} {again}</CheckRow>}
    </div>
  );
}

/** Agents being brought in, by name: the service would start a second one if it was asked again meanwhile. */
const bringing = new Map<string, ReturnType<typeof agentBringIn>>();

/** Paper "agent started outside Assieme": Assieme only watches it; Bring it into Assieme starts it in its own copy. */
function OutsideCard({ pane, onChanged, onNotice }: { pane: Pane; onChanged: () => void; onNotice?: (notice: ReactNode) => void }) {
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [error, setError] = useState("");
  const [now, setNow] = useState<Awaited<ReturnType<typeof agentBringIn>> | null>(null);
  /** What the old session still does: null once it has stopped. `kept` is left to the person; the others end by themselves. */
  const oldText = ({ old, role }: NonNullable<typeof now>) => (old === "kept" ? <><code>{role}</code> runs in Assieme. Its old session couldn’t be identified and may still run; close it yourself</>
    : old === "starting" ? <><code>{role}</code> is still starting. Its Terminal session stops once it runs</>
    : old === "asks" ? <><code>{role}</code> has a question for you first. Its Terminal session stops once you answer</> : null);
  const refused = <>Assieme couldn’t start its <code>{pane.role}</code>; the Terminal session still runs.</>;
  // The card goes once the new agent takes this row, also before the service has answered: what is left for the person to
  // do stays in a notice.
  const tell = (state: "note" | "failed" | "needs", text: ReactNode, ms?: number) => onNotice?.(<Notice state={state} ms={ms} onDone={() => onNotice(null)}>{text}</Notice>);
  const tellOld = (got: typeof now) => {
    const text = got && oldText(got);
    if (text) tell(got.old === "asks" ? "needs" : "note", text, got.old === "kept" ? 0 : undefined);
  };
  const gone = useRef(false);
  const left = useRef(() => {});
  left.current = () => tellOld(now);
  useEffect(() => {
    gone.current = false;
    if (bringing.has(pane.role)) void bring(); // the person came back to it
    return () => { gone.current = true; left.current(); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once a card
  const bring = async () => {
    setState("busy");
    setError("");
    try {
      const name = pane.role;
      const call = bringing.get(name) ?? agentBringIn(name).finally(() => bringing.delete(name));
      bringing.set(name, call);
      const got = await call;
      if (gone.current) tellOld(got);
      setNow(got);
      setState("done");
      onChanged();
    } catch (e) {
      if (gone.current) tell("failed", <>{refused} {errorText(e)}</>, 0);
      setState("idle");
      setError(errorText(e));
    }
  };
  return (
    <div className="panel-card watch" data-testid="card" data-card>
      <div className="card-big">Assieme can only watch this agent</div>
      <p className="card-sub">It runs in Terminal, so you answer it there. If it stops making progress, Assieme tells you here but can’t fix it.</p>
      {state === "idle" && !error && (
        <div className="card-row">
          <span className="grow">Bring it into Assieme so you can answer it here and Assieme fixes its problems on its own.</span>
          <Key kind="primary" onClick={() => void bring()}>Bring it into Assieme</Key>
        </div>
      )}
      {state === "busy" && <>
        <p className="card-sub">Assieme starts a new <code>{pane.role}</code> in its own copy, with the same task, conversation and unsaved edits. The Terminal session
          stops once the new <code>{pane.role}</code> runs.</p>
        <CheckRow state="running">Starting <code>{pane.role}</code> in Assieme…</CheckRow>
      </>}
      {state === "done" && now && (oldText(now) ? <CheckRow state={now.old === "starting" ? "running" : now.old === "asks" ? "warn" : "note"}>{oldText(now)}</CheckRow>
        : <CheckRow state="done"><code>{now.role}</code> runs in Assieme{now.old ? ", and its Terminal session has stopped" : ". Assieme can now answer and fix it"}</CheckRow>)}
      {error && <CheckRow state="failed" detail={error}>{refused} <TextAction onClick={() => void bring()}>Try again</TextAction></CheckRow>}
    </div>
  );
}

/** Paper "After stopping planner": it returns to its conversation, or starts again where that isn't possible. */
function Stopped({ team, role, canReturn, onAct }: { team: string; role: string; canReturn?: boolean;
  onAct: (call: () => Promise<{ ok: boolean; detail: string }>) => Promise<void> }) {
  const band = useBand(team);
  const [busy, setBusy] = useState(false);
  const back = async () => {
    setBusy(true);
    await onAct(() => (canReturn ? teamBringBack(team, role).then(() => ({ ok: true, detail: "" })) : agentRestart(team, role)));
    setBusy(false);
  };
  return (
    <div className="panel-said stopped">
      <Musician instrument={(band[role] ?? guessSeat(role)).musician} role={role} state="exited" noDot />
      <p role="status"><code>{role}</code> stopped. <TextAction disabled={busy} onClick={() => void back()}>{busy ? "Starting…" : canReturn ? "Bring back" : "Start again"}</TextAction></p>
    </div>
  );
}

/** The panel's card that asks the person: the usage warning stands in its own box, and Assieme's card asks nobody. */
const waits = (p: Pane) => `${p.state}/${p.fix?.id ?? ""}`;
const HEAVY: Record<Queued["what"], [what: string, again: string]> = {
  test: ["the full tests", "them"], build: ["a build", "one"], job: ["a heavy command", "one"],
};

/** Paper "Running: an agent waits for its turn": what it waits for, who runs now, and Start it now. */
function QueuedNote({ team, role, queued: { what, at, behind }, onChanged, onError }: {
  team: string; role: string; queued: Queued; onChanged: () => void; onError: (text: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const [started, setStarted] = useState(false); // until the next look at the team
  const start = async () => {
    setBusy(true);
    try {
      const r = await queueStartNow(team, role);
      if (r.ok) setStarted(true);
      else onError(r.detail);
      onChanged();
    } catch (e) {
      onError(errorText(e));
    }
    setBusy(false);
  };
  if (started) return null;
  const runs = behind && (behind.review ? "Assieme tests an agent’s work now. "
    : `${behind.role ? `\`${behind.role}\`` : "An agent of another team"} runs ${behind.what === what ? HEAVY[what][1] : HEAVY[behind.what][0]} now. `);
  return (
    <div className="panel-queued" role="status" data-testid="queued">
      <InlineNote tone="neutral" beside title={`Waits to run ${HEAVY[what][0]}.`} text={`${runs ?? ""}Starts by itself, at ${at} at the latest.`}
        actions={<TextAction size="sm" disabled={busy} onClick={() => void start()}>Start it now</TextAction>} />
    </div>
  );
}

/** "Sent to planner at 14:31": what an answer shows until the agent moves on. */
const sentOf = (a: Answer, p: Pane) => ({ label: a.label!, at: a.held?.at ?? clock(new Date(a.nonce)), held: a.held, was: waits(p) });
/** What the agent and Assieme did, beside the terminal: closed until the person opens it, then the same for every agent. */
const HISTORY_KEY = "assieme.history";
const ASKS = ".agent-panel > .ui-card.needs, .agent-panel > .ui-card.note";

export default function AgentPanel({ team, pane, panes = [pane], limits = {}, fixes, failed, waitsFor, cut, review, watchOnly = false, full = false, alone = false, done = false, onFindings, onReview, onChanged, onFullSize, answered = null, onAnswered, focusTell, delivery, queue, mark, onActivity, onMerged, onNotice }: {
  team: string;
  pane: Pane;
  /** The team's agents: others stopped by the same cause share one card, and the usage warning names those on its plan. */
  panes?: Pane[];
  /** Plan limits by agent kind. */
  limits?: Record<string, Limit>;
  /** Assieme's fix rows for this agent, newest first. */
  fixes: ActivityRow[];
  /** Not shown: the card names the task that waits, not the agents. WindowPanel still passes it. */
  waiters?: string[];
  /** Its start failed: why, and when ("14:30"). */
  failed: { reason: string; at: string | null } | null;
  /** It hasn't started: what it waits for before it starts by itself. */
  waitsFor?: WaitFor | null;
  /** Its team runs again after a restart, a crash or a quit, and these agents didn't come back. */
  cut?: CutOffTeam;
  review: ReviewWaiting | null;
  /** It has finished, also when it has no change to review. */
  done?: boolean;
  /** Its own findings are open: opens them. */
  onFindings?: () => void;
  /** Started outside Assieme: Assieme only watches it. */
  watchOnly?: boolean;
  full?: boolean;
  /** In the agent's own window (Paper "More windows 3"): the head is the window's top bar, and the terminal is the panel. */
  alone?: boolean;
  onReview: (team: string, role: string) => void;
  onChanged: () => void;
  onFullSize: (full: boolean) => void;
  /** What the person last answered this agent, here, on Team overview or from the command palette. */
  answered?: Answer | null;
  /** An answer given here, or null once it is taken back. */
  onAnswered?: (a: Answer | null) => void;
  /** Each change moves focus to its terminal, or to its question. */
  focusTell?: number;
  /** "Deliver now, keep my text", shared with ⌘⇧M. */
  delivery: Delivery;
  /** The team's changes to review in merge order, and how to open another of them. */
  queue?: ReviewQueue;
  /** The person's follow-up mark on this agent. */
  mark?: { on: boolean; toggle: () => void };
  /** The narrow window's "Assieme: 1 ›": Activity, where Assieme's work on it is listed. */
  onActivity?: () => void;
  /** A merge from the finished card (its claim check answered). */
  onMerged?: (m: MergeResult) => void;
  /** What stays to be said once this panel has gone. */
  onNotice?: (notice: ReactNode) => void;
}) {
  const [d, setD] = useKept<Detail | null>(`agent/${team}/${pane.role}`); // undefined: not answered yet; null: the first answer failed
  const [work, setWork] = useState<AgentWork | null>(null);
  const [details, setDetails] = useState(false);
  const [sent, setSent] = useState<{ label: string; at: string; held: HeldAnswer | null; was: string } | null>(() =>
    answered?.label && isAnswered(answered, pane) ? sentOf(answered, pane) : null);
  const [sentClosed, setSentClosed] = useState(false); // its Notice was closed; the card stays answered
  useEffect(() => setSentClosed(false), [sent]);
  const [hinted, setHinted] = useState<Sent | null>(null);
  const [draft, setDraft, restored] = useUnsent(team, pane.role, "reply");
  const [replied, setReplied] = useState<Sent | null>(null);
  const [said, setSaid] = useState("");
  const [note, setNote] = useState("");
  const [removing, setRemoving] = useState(false);
  const [readAt] = useState(() => clock(new Date()));
  const [elsewhere, setElsewhere] = useState(false); // the terminal shows in another window (Paper "More windows 4")
  const [now, setNow] = useState(Date.now());
  const [history, setHistory] = useState(() => localStorage.getItem(HISTORY_KEY) === "1");
  const term = useRef<HTMLDivElement>(null);
  const [typing, setTyping] = useState(false); // typing goes to the terminal
  // a terminal that leaves the page with the focus in it says no blur: another agent's, or one taken by another window
  useEffect(() => { if (typing && !term.current?.querySelector("textarea:focus")) setTyping(false); });
  const pv = usePreviews(3000, onReview);
  const role = pane.role;

  const known = useRef(d);
  known.current = d;
  usePoll(async (live) => {
    // each shows as soon as it answers: a slow agent.work held the list back for seconds (bug 49)
    await Promise.all([
      // a failed poll leaves the last answer; the list says when the brain is away
      agentDetail(team, role).then((got) => { if (live()) setD(got ?? null); }, () => { if (live()) setD(known.current ?? null); }),
      agentWork(team, role).catch(() => null).then((w) => { if (live()) setWork(w); }),
    ]);
  }, 5000, [team, role]);

  // What the agent is doing now: a new question, pause or state ends "Sent …", "Sent your hint …" and a ••• note.
  const was = waits(pane);
  const unsent = !!pane.fix?.failed; // the answer never arrived: the question is back, with the reason
  // "Sent …" stays until the agent moves on, and at least while the answer is held (Undo lasts that long).
  useEffect(() => {
    if (sent && (was !== sent.was || unsent) && !(sent.held && sent.held.until > now)) setSent(null);
  }, [was, sent, now, unsent]);
  useEffect(() => {
    if (!sent?.held || sent.held.until <= Date.now()) return;
    const t = setTimeout(() => setNow(Date.now()), sent.held.until - Date.now() + 50); // once, when the hold ends
    return () => clearTimeout(t);
  }, [sent]);
  const first = useRef(was);
  useEffect(() => {
    if (first.current === was) return;
    first.current = was;
    setHinted(null);
    setReplied(null);
    setSaid("");
  }, [was]);
  // An answer sent from the command palette shows here as if pressed on the card. Only a new one: the panel remounts
  // when another agent is chosen, and an old answer would cover the question asked since.
  const seenAnswer = useRef(answered?.nonce);
  useEffect(() => {
    if (!answered || answered.nonce === seenAnswer.current) return;
    seenAnswer.current = answered.nonce;
    if (answered.role === role && answered.label) setSent(sentOf(answered, pane));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [answered]);

  // "+ New instruction" opens this agent with typing in its terminal; one that needs the person opens at that card.
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!focusTell) return;
    const card = panel.current?.querySelector<HTMLElement>(ASKS);
    if (card) card.tabIndex = -1;
    (card ?? term.current)?.focus();
  }, [focusTell]);

  const reply = () => term.current?.focus();
  const replyHere: Reply | undefined = pane.reachable === false ? undefined
    : { draft, setDraft, restored, last: replied, sent: (s) => { setDraft(null); setReplied(s); onChanged(); } };
  const act = async (call: () => Promise<{ ok: boolean; detail: string }>) => {
    try {
      const r = await call();
      setNote(r.ok ? "" : r.detail);
    } catch (e) {
      setNote(errorText(e));
    }
    onChanged();
  };
  const undo = async (held: HeldAnswer) => {
    try {
      const r = await answerUndo(held.id);
      if (r.ok) {
        setSent(null);
        onAnswered?.(null);
      }
      else setNote(r.detail);
    } catch (e) {
      setNote(errorText(e));
    }
    onChanged();
  };

  const p = pv.of(team, role);

  const finished = () => {
    const n = review?.ahead ?? 0;
    const at = work?.finished_at ?? (pane.since_s != null ? clock(new Date(Date.now() - pane.since_s * 1000)) : null);
    return (
      <FinishedCard team={team} role={role} at={at} stopped={pane.settling} ahead={n} tip={review?.tip} tested={review?.tests ? JSON.stringify(review.tests) : undefined} summary={work?.summary ?? null}
        preview={p?.state === "running" ? `Preview running at ${host(p)}` : p?.state === "failed" ? "The preview didn’t start" : ""}
        tone={p?.state === "failed" ? "note" : "neutral"} onReview={() => onReview(team, role)} onMerged={onMerged} queue={queue} onFindings={onFindings}
        keys={<>
          {!p && n > 0 && <Key disabled={pv.busy} onClick={() => pv.start(team, role)}>Start preview</Key>}
          {p?.state === "running" && <Key onClick={() => p.url && openLink(p.url)}>Open preview</Key>}
          {p?.state === "failed" && <Key onClick={() => onReview(team, role)}>See why</Key>}
          {p && p.state !== "failed" && <Key disabled={pv.busy} onClick={() => pv.stop(team, role)}>Stop preview</Key>}
        </>} />
    );
  };
  const card = (() => {
    if (watchOnly) return <OutsideCard pane={pane} onChanged={onChanged} onNotice={onNotice} />;
    if (sent) return null; // answered: the Notice below says what went (Paper "after answering")
    if (hinted?.waiting) return <div className="panel-said sent"><HeldLine /></div>;
    if (hinted) return <p className="panel-said sent" role="status"><span className="ok"><StatusMark state="done" />Sent your hint at {hinted.at}. <code>{role}</code> is working again</span></p>;
    const gone = pane.live ? undefined : cut?.agents.find((a) => a.role === role); // its pane is newer than the list of who is missing
    if (cut && gone) {
      const back = <ReturnCard cut={cut} agent={gone} onChanged={onChanged} onNote={setNote} />;
      return review?.ahead ? <>{back}{finished()}</> : back;
    }
    if (failed) {
      const signin = /sign/i.test(failed.reason);
      return (
        <QuestionCard testId="card" tone="needs" label={failed.at ? `Didn’t start at ${failed.at}` : "Didn’t start"} question={failed.reason}
          actions={<>
            {signin ? <SignIn team={team} pane={pane} onChanged={onChanged} />
              : <Key kind="primary" onClick={() => void act(() => agentRestart(team, role))}>Try again</Key>}
            <Key onClick={() => setRemoving(true)}>Remove agent…</Key>
          </>}>
          <p className="card-sub">{signin && <>Sign in, and <code>{role}</code> starts by itself. </>}The rest of the team keeps working.</p>
        </QuestionCard>
      );
    }
    if (waitsFor)
      return (
        <div className="panel-card" data-testid="card" data-card>
          <div className="card-who"><span>Waiting to start</span></div>
          <div className="card-big">{startsOnce(waitsFor)}.</div>
          <p className="card-sub"><code>{role}</code> starts by itself. The rest of the team keeps working.</p>
          <div className="card-buttons">
            {waitsFor.kind === "signin" && <SignIn team={team} pane={pane} onChanged={onChanged} />}
            <Key onClick={() => setRemoving(true)}>Remove agent…</Key>
          </div>
        </div>
      );
    if (pane.state === "exited") {
      const stopped = <Stopped team={team} role={role} canReturn={pane.can_return} onAct={act} />;
      // its change stays to review after it stops, and after a merge is undone (bug 59)
      return review?.ahead ? <>{stopped}{finished()}</> : stopped;
    }
    if (pane.fix || (pane.state === "stuck" && fixes.some((r) => r.outcome === "checking")))
      return <NeedsCard team={team} pane={pane} panes={panes} doing={work?.doing ? work.task : null} fixes={fixes} place="agent" reply={replyHere}
        onTerminal={reply} onChanged={onChanged} onHinted={setHinted} onNote={setNote}
        onSent={(label, held) => {
          const a = { role, label, held: held ?? null, nonce: Date.now(), key: asked(pane) };
          setSent(sentOf(a, pane));
          onAnswered?.(a);
        }} />;
    if ((review?.ahead || p || (done && (work?.summary || onFindings))) && pane.state !== "working") return finished();
    return null;
  })();

  const subtitle = watchOnly ? `${kindName(pane.agent)}: started outside Assieme, in Terminal`
    : d ? [kindName(d.cli), work?.task ?? d.job].filter(Boolean).join(": ") : "";
  const terminal = pane.address && <Terminal session={pane.session ?? "assieme"} address={pane.address} typing={pane.live && !watchOnly} own={alone} onElsewhere={setElsewhere} />;

  const flag = mark && (
    <span className="panel-flag">
      <IconButton icon="flag" on={mark.on} aria-label={`Mark ${role} for follow-up`} onClick={mark.toggle} />
      <span className="panel-flag-tip" aria-hidden="true">{mark.on ? "Remove the mark" : "Mark for follow-up"}{!alone && <kbd>⌘⇧L</kbd>}</span>
    </span>
  );
  const beside = !full && !watchOnly && !alone; // its history has room beside the terminal
  const showHistory = (open: boolean) => {
    setHistory(open);
    try { localStorage.setItem(HISTORY_KEY, open ? "1" : ""); } catch { /* not remembered */ }
  };
  const historyAction = beside && (
    <TextAction size="sm" className="history-action" aria-expanded={history} onClick={() => showHistory(!history)}>{history ? "Hide history" : "Show history"}</TextAction>
  );
  const fullSize = <TextAction size="sm" onClick={() => onFullSize(!full)}>{full ? "Show the list" : "Open full size"}</TextAction>;

  return (
    <div className="agent-panel" ref={panel}>
      {alone ? (
        <div className="panel-head panel-bar" data-tauri-drag-region>
          <img className="brand" src={mark16} srcSet={`${mark32} 2x`} width="16" height="16" alt="" data-tauri-drag-region />
          <h2 data-tauri-drag-region><code>{role}</code></h2>
          <span className="panel-team" data-tauri-drag-region>{team}</span>
          {flag}
          <AgentPanelMenu team={team} role={role} agent={pane.agent} full={false} alone only={!panes.some((p) => p.role !== role && p.state !== "exited")} question={pane.state === "asking" ? pane.fix?.text : null} holds={pane.holds}
            onDetails={() => setDetails(true)} onFullSize={onFullSize} onChanged={onChanged} onNote={setSaid} />
        </div>
      ) : (
        // its line is kept while it loads, so the card's keys never move
        <PanelHeader name={role} mono line={subtitle || "\u00a0"} end={<>
          {flag}
          <AgentPanelMenu team={team} role={role} agent={pane.agent} full={full} only={!panes.some((p) => p.role !== role && p.state !== "exited")} question={pane.state === "asking" ? pane.fix?.text : null} holds={pane.holds}
            onDetails={() => setDetails(true)} onFullSize={onFullSize} onChanged={onChanged} onNote={setSaid} />
        </>} />
      )}
      {said && !(pane.state === "exited" && said === stoppedNote(role)) && <p className="panel-said" role="status">{withCode(said)}</p>}
      {note && <p className="panel-note" role="alert">{note}</p>}
      {!watchOnly && <div className="panel-usage"><UsageCard team={team} pane={pane} panes={panes} limits={limits} onChanged={onChanged} /></div>}
      {card}
      {pane.queued && <QueuedNote team={team} role={role} queued={pane.queued} onChanged={onChanged} onError={setNote} />}
      {sent && !sentClosed && (
        <Notice key={`${sent.at}/${sent.label}`} onDone={() => setSentClosed(true)}
          action={sent.held && sent.held.until > Math.max(now, Date.now()) ? <TextAction size="sm" onClick={() => void undo(sent.held!)}>Undo</TextAction> : undefined}>
          Sent to <code>{role}</code> at {sent.at}: “{sent.label}”
        </Notice>
      )}
      <div className="panel-lower">
        <div className="panel-term" ref={term} data-terminal tabIndex={-1}
          onFocus={(e) => {
            if (e.target === e.currentTarget) e.currentTarget.querySelector<HTMLElement>("textarea")?.focus();
            else if (e.target.matches("textarea")) setTyping(true); // the terminal's own; the find bar is an input
          }}
          onBlur={(e) => { if (e.target.matches("textarea")) setTyping(false); }}>
          {watchOnly ? (
            <TerminalFrame title="Last screen, read only" action={alone ? undefined : fullSize} aside={<span className="term-aside">Read at {readAt}</span>}>{terminal}</TerminalFrame>
          ) : (
            <TerminalFrame title="Terminal" focused={typing} aside={alone || (elsewhere && !full) ? undefined : "⌘L to leave"}
              action={<>{historyAction}{!alone && (!elsewhere || full) && fullSize}</>}
              foot={<MessageWaiting key={role} pane={pane} delivery={delivery} />}>
              {terminal}
            </TerminalFrame>
          )}
        </div>
        {beside && (
          <div className="panel-fold">
            <span className="last">{d?.recent[0] && <><time>{d.recent[0].at}</time> <Recent text={d.recent[0].text} /></>}</span>
            <TextAction size="sm" onClick={() => setDetails(true)}>What <code>{role}</code> did ›</TextAction>
            {fixes.length > 0 && <button type="button" className="assieme" onClick={onActivity}>Assieme: {fixes.length} ›</button>}
          </div>
        )}
        {beside && history && (
          <div className="panel-side">
            {pane.subagents && (
              <section data-testid="subagents">
                <h3>Subagents <code>{role}</code> started</h3>
                {pane.subagents.map((s, i) => <CheckRow key={i} state={s.state === "silent" ? "note" : s.state}
                  detail={`${s.state === "silent" ? "No output, " : ""}${s.seconds < 60 ? "under 1 min" : `${Math.round(s.seconds / 60)} min`}`}>{s.task}</CheckRow>)}
              </section>
            )}
            <section data-testid="agent-did">
              <h3>What <code>{role}</code> did</h3>
              {(d?.recent ?? []).map((r, i) => <div className="did-row" key={i}><span className="did-at">{r.at}</span><span><Recent text={r.text} /></span></div>)}
              {d === undefined && <p className="fine">Loading…</p>}
              {d && !d.recent.length && <p className="fine">No actions yet.</p>}
            </section>
            {fixes.length > 0 && (
              <section className="assieme-did" data-testid="assieme-did">
                <h3>What Assieme did</h3>
                {fixes.map((r, i) => <FixRow key={r.id ?? i} row={r} compact team={team} panel={role} onChanged={onChanged} />)}
              </section>
            )}
          </div>
        )}
      </div>
      {details && <AgentDetail team={team} role={role} alone={alone} onClose={() => setDetails(false)} onChanged={onChanged} />}
      {removing && (
        <Sheet title={<>Remove <code>{role}</code> from the team?</>} onClose={() => setRemoving(false)}
          actions={<><Key onClick={() => { setRemoving(false); void act(() => agentRemove(team, role)); }}>Remove</Key>
            <Key kind="primary" onClick={() => setRemoving(false)}>Keep it</Key></>}>
          <p>Its copy and changes stay.</p>
        </Sheet>
      )}
      {pv.sheet}
    </div>
  );
}
