// The panel for one agent (Paper "Main window": agent selected (A), Assieme fixing an agent, paused after a fix that
// didn't work, finished agent with preview running, failed start, agent started outside Assieme, action results): its
// card, its live terminal, what it did and what Assieme did.
import { useEffect, useRef, useState } from "react";
import { agentBringIn, agentDetail, agentRemove, agentRestart, agentSignin, agentWork, answerUndo, fixStop, openLink, signinOutcome,
  type ActivityRow, type AgentDetail as Detail, type AgentWork, type HeldAnswer, type Limit, type MergeResult, type Pane, type ReviewWaiting, type SigninOutcome, type WaitFor } from "./bridge";
import AgentDetail, { Recent } from "./AgentDetail";
import { AgentPanelMenu } from "./AgentPanelMenu";
import FinishedCard from "./FinishedCard";
import FixButtons, { AgentReply, ReplySent, TellField, useUnsent, type Reply, type Sent } from "./FixButtons";
import { HeldLine, MessageWaiting, type Delivery } from "./MessageWaiting";
import { GroupCard, groupOf, NotAProblem, UsageCard } from "./NeedsCards";
import FixRow, { didText } from "./FixRow";
import { startsOnce } from "./listModel";
import type { Step } from "./mergeOrder";
import { kindName } from "./kinds";
import { host, usePreviews } from "./Preview";
import Terminal from "./Terminal";
import { AssiemeBadge, CheckRow, IconButton, Key, Notice, Sheet, Spinner, StatusMark, TerminalFrame, TextAction, withCode } from "./ui";
import "./AgentPanel.css";
import mark16 from "./assets/topbar-16-ivory.png";
import mark32 from "./assets/topbar-32-ivory.png";
import { clock, errorText, sentence, upperFirst } from "./format";
import { usePoll } from "./usePoll";

const mins = (s: number | null) => (s === null || s < 60 ? "" : `${Math.round(s / 60)} min`);
const RULE_NAMES = { high_tokens: "High token use", keeps_acting: "Keeps acting when blocked" } as const;
/** The pause card's label: Assieme's own pause after a suggestion, or the rule that paused it (Paper "pause card"). */
const pausedBy = (p: { at: string; reason?: string }) => {
  const rule = RULE_NAMES[p.reason as keyof typeof RULE_NAMES];
  return rule ? `Paused by the ${rule} rule at ${p.at}` : `Paused by Assieme at ${p.at}: no progress after a suggestion`;
};

/** "HH:MM" minus some minutes. */
function before(at: string, minutes: number) {
  const [h, m] = at.split(":").map(Number);
  if (Number.isNaN(h) || Number.isNaN(m)) return at;
  return clock(new Date(2000, 0, 1, h, m - minutes));
}

/** "No progress for 9 min: the same test failed 4 times." */
function problem(row: ActivityRow) {
  const m = row.measured;
  if (!m) return `${row.problem ?? row.title}.`.replace(/\.\.$/, ".");
  const what = m.what ? upperFirst(m.what) : "";
  if (row.action === "nudge" && m.minutes != null) return `No progress for ${m.minutes} min${what ? `: ${m.what.charAt(0).toLowerCase()}${m.what.slice(1)}` : ""}.`;
  return `${what}.`;
}

/** Paper "Assieme fixing an agent": what Assieme saw, what it did, how long it keeps checking. */
function AssiemeCard({ team, role, row, replyHere, onTerminal, onChanged }: {
  team: string; role: string; row: ActivityRow; replyHere?: Reply; onTerminal: () => void; onChanged: () => void;
}) {
  const [shown, setShown] = useState(false);
  const [note, setNote] = useState("");
  const [stopping, setStopping] = useState(false);
  const noticed = row.measured?.minutes != null ? before(row.at, row.measured.minutes) : null;
  const stop = async () => {
    setStopping(true);
    try {
      const r = await fixStop(team, role);
      setNote(r.ok ? "" : r.detail);
      onChanged();
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setStopping(false);
    }
  };
  return (
    <div className="panel-card assieme" data-testid="card" data-card>
      <div className="card-who assieme"><AssiemeBadge /><span>Assieme is on it. Started on its own at {row.at}</span></div>
      <div className="card-big">{problem(row)}</div>
      <div className="card-steps">
        {noticed && <><span className="step"><StatusMark state="done" /> No progress since {noticed}</span><i className="step-line" /></>}
        <span className="step"><StatusMark state="done" /> {upperFirst(didText(row))} {row.at}</span>
        <i className="step-line" />
        <span className="step-now"><Spinner label={null} /> Checking{row.check_until ? ` until ${row.check_until}` : ""}</span>
        <i className="step-line" />
        <span className="step-next">Fixed or Still stuck</span>
      </div>
      {shown && row.sent && <pre className="card-sent">{row.sent}</pre>}
      {note && <p className="card-note" role="alert">{note}</p>}
      <div className="card-buttons">
        <TextAction className="soft" disabled={stopping} onClick={() => void stop()}>Stop the fix</TextAction>
        <TextAction className="reply" onClick={() => (replyHere ? replyHere.setDraft(replyHere.draft ?? "") : onTerminal())}>Write a reply</TextAction>
        <span className="grow" />
        <span className="card-aside">
          {row.sent && !shown && <button type="button" className="card-link" onClick={() => setShown(true)}>Show the message Assieme sent ›</button>}
          {row.check_until && <small>Assieme keeps checking until {row.check_until} after you reply.</small>}
        </span>
      </div>
      {replyHere && replyHere.draft !== null ? <AgentReply team={team} role={role} replyHere={replyHere} />
        : replyHere?.last && <ReplySent {...replyHere.last} />}
    </div>
  );
}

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
      {error ? <span className="bad">{error} {again}</span>
        : !out || out.state === "waiting"
          ? <CheckRow state="running">Waiting for you to finish in the browser. <TextAction onClick={() => void start()}>Open the sign-in page again</TextAction></CheckRow>
        : out.state === "signed_in" ? <CheckRow state="done">Signed in. <code>{pane.role}</code> is starting</CheckRow>
        : out.state === "timed_out" ? <span className="bad">No sign-in after 5 min. {again}</span>
        : out.state === "cancelled" ? <span className="bad">Sign-in was cancelled. {again}</span>
        : out.state === "no_plan" ? <span className="bad">This account’s plan doesn’t include {kind}. <TextAction onClick={() => void start()}>Use another account</TextAction></span>
        : <span className="bad">{out.detail || "Sign-in didn’t work."} {again}</span>}
    </div>
  );
}

/** Paper "agent started outside Assieme": Assieme only watches it; Bring it into Assieme starts it in its own copy. */
function OutsideCard({ pane, onChanged }: { pane: Pane; onChanged: () => void }) {
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [error, setError] = useState("");
  const bring = async () => {
    setState("busy");
    setError("");
    try {
      await agentBringIn(pane.role);
      setState("done");
      onChanged();
    } catch (e) {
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
      {state === "busy" && <CheckRow state="running">Starting <code>{pane.role}</code> in Assieme…</CheckRow>}
      {state === "done" && <CheckRow state="done"><code>{pane.role}</code> runs in Assieme. Assieme can now answer and fix it</CheckRow>}
      {error && <p className="card-result bad">Assieme couldn’t start its {pane.role}; the Terminal session still runs. <TextAction onClick={() => void bring()}>Try again</TextAction>
        <span className="sr-only"> {error}</span></p>}
    </div>
  );
}

export default function AgentPanel({ team, pane, panes = [pane], limits = {}, fixes, waiters, failed, waitsFor, review, watchOnly = false, full = false, alone = false, done = false, onFindings, onReview, onChanged, onFullSize, answered = null, focusTell, delivery, queue, mark, onActivity, onMerged }: {
  team: string;
  pane: Pane;
  /** The team's agents: others stopped by the same cause share one card, and the usage warning names those on its plan. */
  panes?: Pane[];
  /** Plan limits by agent kind. */
  limits?: Record<string, Limit>;
  /** Assieme's fix rows for this agent, newest first. */
  fixes: ActivityRow[];
  /** The agents it holds up while it waits for the person. */
  waiters: string[];
  /** Its start failed: why. */
  failed: { reason: string } | null;
  /** It hasn't started: what it waits for before it starts by itself. */
  waitsFor?: WaitFor | null;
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
  /** An answer sent from the command palette, with its hold. */
  answered?: { role: string; label: string; held: HeldAnswer | null; nonce: number } | null;
  /** Each change moves focus to its "Tell …" field, or to its question. */
  focusTell?: number;
  /** Send now, shared with ⌘⇧M. */
  delivery: Delivery;
  /** The team's changes to review in merge order, and how to open another of them. */
  queue?: { order: Step[]; onSelect: (role: string) => void };
  /** The person's follow-up mark on this agent. */
  mark?: { on: boolean; toggle: () => void };
  /** The narrow window's "Assieme: 1 ›": Activity, where Assieme's work on it is listed. */
  onActivity?: () => void;
  /** A merge from the finished card (its claim check answered). */
  onMerged?: (m: MergeResult) => void;
}) {
  const [d, setD] = useState<Detail | null | undefined>(undefined); // undefined: not answered yet
  const [work, setWork] = useState<AgentWork | null>(null);
  const [details, setDetails] = useState(false);
  const [sent, setSent] = useState<{ label: string; at: string; held: HeldAnswer | null; was: string } | null>(null);
  const [sentClosed, setSentClosed] = useState(false); // its Notice was closed; the card stays answered
  useEffect(() => setSentClosed(false), [sent]);
  const [hinted, setHinted] = useState<Sent | null>(null);
  const [draft, setDraft, restored] = useUnsent(team, pane.role, "reply");
  const [replied, setReplied] = useState<Sent | null>(null);
  const [said, setSaid] = useState<{ text: string; startAgain?: boolean } | null>(null);
  const [note, setNote] = useState("");
  const [removing, setRemoving] = useState(false);
  const [readAt] = useState(() => clock(new Date()));
  const [elsewhere, setElsewhere] = useState(false); // the terminal shows in another window (Paper "More windows 4")
  const [now, setNow] = useState(Date.now());
  const term = useRef<HTMLDivElement>(null);
  const pv = usePreviews(3000, onReview);
  const role = pane.role;

  usePoll(async (live) => {
    // each shows as soon as it answers: a slow agent.work held the list back for seconds (bug 49)
    await Promise.all([
      // a failed poll leaves the last answer; the list says when the brain is away
      agentDetail(team, role).then((got) => { if (live()) setD(got ?? null); }, () => { if (live()) setD((was) => was ?? null); }),
      agentWork(team, role).catch(() => null).then((w) => { if (live()) setWork(w); }),
    ]);
  }, 5000, [team, role]);

  // What the agent is doing now: a new question, pause or state ends "Sent …", "Sent your hint …" and a ••• note.
  const was = `${pane.state}/${pane.fix?.id ?? ""}`;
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
    setSaid(null);
  }, [was]);
  // An answer sent from the command palette shows here as if pressed on the card. Only a new one: the panel remounts
  // when another agent is chosen, and an old answer would cover the question asked since.
  const seenAnswer = useRef(answered?.nonce);
  useEffect(() => {
    if (!answered || answered.nonce === seenAnswer.current) return;
    seenAnswer.current = answered.nonce;
    if (answered.role === role) setSent({ label: answered.label, at: answered.held?.at ?? clock(new Date()), held: answered.held, was });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [answered]);

  // "+ New instruction" opens this agent at its "Tell …" field (TellField takes it); one that needs the person opens at
  // that card instead, which hides the field.
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const card = focusTell ? panel.current?.querySelector<HTMLElement>(".panel-card.needs") : null;
    if (!card) return;
    card.tabIndex = -1;
    card.focus();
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
      if (r.ok) setSent(null);
      else setNote(r.detail);
    } catch (e) {
      setNote(errorText(e));
    }
    onChanged();
  };

  const checking = fixes.find((r) => r.outcome === "checking");
  const p = pv.of(team, role);
  const holding = waiters.length ? `holding up ${waiters.join(" and ")}` : work?.doing && work.task ? `holding up ${work.task}` : "";

  const finished = () => {
    const n = review?.ahead ?? 0;
    const at = work?.finished_at ?? (pane.since_s != null ? clock(new Date(Date.now() - pane.since_s * 1000)) : null);
    return (
      <FinishedCard team={team} role={role} at={at} ahead={n} tip={review?.tip} summary={work?.summary ?? null}
        preview={p?.state === "running" ? `Preview running at ${host(p)}` : ""} onReview={() => onReview(team, role)} onMerged={onMerged} queue={queue} onFindings={onFindings}
        keys={<>
          {!p && n > 0 && <Key disabled={pv.busy} onClick={() => pv.start(team, role)}>Start preview</Key>}
          {p?.state === "running" && <Key onClick={() => p.url && openLink(p.url)}>Open preview</Key>}
          {p?.state === "failed" && <Key onClick={() => onReview(team, role)}>See why</Key>}
          {p && p.state !== "failed" && <Key disabled={pv.busy} onClick={() => pv.stop(team, role)}>Stop preview</Key>}
        </>} />
    );
  };
  const card = (() => {
    if (watchOnly) return <OutsideCard pane={pane} onChanged={onChanged} />;
    if (sent) return null; // answered: the Notice below says what went (Paper "after answering")
    if (hinted?.waiting) return <div className="panel-said sent"><HeldLine /></div>;
    if (hinted) return <p className="panel-said sent" role="status"><span className="ok"><StatusMark state="done" />Sent your hint at {hinted.at}. <code>{role}</code> is working again</span></p>;
    if (failed)
      return (
        <div className="panel-card needs" data-testid="card" data-card>
          <div className="card-who needs"><i className="card-dot" /><span>Didn’t start</span></div>
          <div className="card-big">{failed.reason}</div>
          <p className="card-sub">{/sign/i.test(failed.reason)
            ? <>Sign in, and <code>{role}</code> starts by itself. The rest of the team keeps working.</>
            : "The rest of the team keeps working."}</p>
          <div className="card-buttons">
            {/sign/i.test(failed.reason) ? <SignIn team={team} pane={pane} onChanged={onChanged} />
              : <Key kind="primary" onClick={() => void act(() => agentRestart(team, role))}>Try again</Key>}
            <Key onClick={() => setRemoving(true)}>Remove agent…</Key>
          </div>
        </div>
      );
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
    if (pane.state === "exited" && !said?.startAgain) { // Paper "After stopping planner"
      const stopped = <p className="panel-said" role="status"><code>{role}</code> stopped. <TextAction onClick={() => void act(() => agentRestart(team, role))}>Start again</TextAction></p>;
      // its change stays to review after it stops, and after a merge is undone (bug 59)
      return review?.ahead ? <>{stopped}{finished()}</> : stopped;
    }
    if (pane.fix?.pause)
      return (
        <div className="panel-card needs" data-testid="card" data-card>
          <div className="card-who needs"><i className="card-dot" /><AssiemeBadge /><span>{pausedBy(pane.fix.pause)}</span></div>
          <div className="card-big">{withCode(pane.fix.text)}</div>
          {pane.fix.detail && <p className="card-sub">{pane.fix.detail}</p>}
          <FixButtons team={team} pane={pane} onChanged={onChanged} onOpenTerminal={reply} onHinted={setHinted} />
        </div>
      );
    if (pane.state === "stuck" && checking) return <AssiemeCard team={team} role={role} row={checking} replyHere={replyHere} onTerminal={reply} onChanged={onChanged} />;
    const group = checking ? [] : groupOf(panes, pane);
    if (group.length) return <GroupCard team={team} group={group} onChanged={onChanged} />;
    if (pane.fix) {
      const asking = pane.state === "asking" && !pane.fix.budget;
      const time = mins(pane.since_s) ? ` · ${mins(pane.since_s)}` : "";
      const who = pane.fix.budget ? "Paused at the daily limit"
        : asking ? `${role} is asking you${time}` + (holding ? ` · ${holding}` : "")
        : pane.state === "working" || pane.state === "idle" ? "Assieme asks before it fixes this" // Ask first: the agent itself carries on
        : `${role} ${pane.state === "stuck" ? "looks stuck" : "has work waiting"}${time}`;
      const recommended = pane.fix.buttons.find((b) => b.recommended)?.label;
      const big = asking ? `“${pane.fix.text}”` : pane.fix.budget || pane.state === "working" || pane.state === "idle" ? pane.fix.text : pane.detail ? sentence(pane.detail) : pane.fix.text;
      return (
        <div className="panel-card needs" data-testid="card" data-card>
          <div className="card-who needs"><i className="card-dot" /><span>{who}</span></div>
          <div className="card-big">{withCode(big)}</div>
          {asking && recommended && <p className="card-sub card-rec">Recommended by the agent: <b>{recommended}</b></p>}
          {pane.why && !pane.fix.budget && <p className="card-sub card-why">Why: {withCode(pane.why)}</p>}
          {pane.fix.budget && pane.fix.detail && <p className="card-sub">{pane.fix.detail}</p>}
          {pane.command && <pre className={`card-code${pane.state === "stuck" ? " short" : ""}`}>{pane.command}</pre>}
          {pane.reachable === false && <p className="card-sub">It isn’t in a terminal Assieme can reach, so you answer it there.</p>}
          <FixButtons team={team} pane={pane} onChanged={onChanged} onOpenTerminal={reply} replyHere={pane.state === "stuck" ? replyHere : undefined}
            onSent={(label, held) => setSent({ label, at: held?.at ?? clock(new Date()), held, was })}
            more={!pane.fix.budget && pane.key ? <span className="card-end"><NotAProblem team={team} panes={[pane]} onChanged={onChanged} onNote={setNote} /></span> : undefined} />
        </div>
      );
    }
    if ((review?.ahead || p || (done && (work?.summary || onFindings))) && pane.state !== "working") return finished();
    return null;
  })();

  const subtitle = watchOnly ? `${kindName(pane.agent)}: started outside Assieme, in Terminal`
    : d ? [kindName(d.cli), work?.task ?? d.job].filter(Boolean).join(": ") : "";
  const terminal = pane.address && <Terminal session={pane.session ?? "assieme"} address={pane.address} typing={pane.live && !watchOnly} own={alone} onElsewhere={setElsewhere} />;

  return (
    <div className="agent-panel" ref={panel}>
      {alone ? (
        <div className="panel-head panel-bar" data-tauri-drag-region>
          <img className="brand" src={mark16} srcSet={`${mark32} 2x`} width="16" height="16" alt="" data-tauri-drag-region />
          <h2 data-tauri-drag-region>{role}</h2>
          <span className="panel-team" data-tauri-drag-region>{team}</span>
          <AgentPanelMenu team={team} role={role} agent={pane.agent} full={false} alone question={pane.state === "asking" ? pane.fix?.text : null}
            onDetails={() => setDetails(true)} onFullSize={onFullSize} onChanged={onChanged} onNote={setSaid} />
        </div>
      ) : (
      <div className="panel-head">
        <div className="panel-who">
          <h2>{role}</h2>
          <p>{subtitle || "\u00a0"}</p>{/* its line is kept while it loads, so the card's keys never move */}
        </div>
        {mark && (
          <span className="panel-flag">
            <IconButton icon="flag" on={mark.on} aria-label={`Mark ${role} for follow-up`} onClick={mark.toggle} />
            <span className="panel-flag-tip" aria-hidden="true">{mark.on ? "Remove the mark" : "Mark for follow-up"}<kbd>⌘⇧L</kbd></span>
          </span>
        )}
        <AgentPanelMenu team={team} role={role} agent={pane.agent} full={full} question={pane.state === "asking" ? pane.fix?.text : null}
          onDetails={() => setDetails(true)} onFullSize={onFullSize} onChanged={onChanged} onNote={setSaid} />
      </div>
      )}
      {said && <p className="panel-said" role="status">{said.text}{said.startAgain && <> <TextAction onClick={() => { setSaid(null); void act(() => agentRestart(team, role)); }}>Start again</TextAction></>}</p>}
      {note && <p className="panel-note" role="alert">{note}</p>}
      {!watchOnly && <UsageCard team={team} pane={pane} panes={panes} limits={limits} onChanged={onChanged} />}
      {card}
      {sent && !sentClosed && (
        <Notice key={`${sent.at}/${sent.label}`} onDone={() => setSentClosed(true)}
          action={sent.held && sent.held.until > Math.max(now, Date.now()) ? <TextAction size="sm" onClick={() => void undo(sent.held!)}>Undo</TextAction> : undefined}>
          Sent to <code>{role}</code> at {sent.at}: “{sent.label}”
        </Notice>
      )}
      <div className="panel-lower">
        <div className="panel-term" ref={term} data-terminal tabIndex={-1}
          onFocus={(e) => e.target === e.currentTarget && e.currentTarget.querySelector<HTMLElement>("textarea")?.focus()}>
          {watchOnly ? (
            <TerminalFrame title="Last screen, read only" aside={<span className="term-aside">Read at {readAt}</span>}>{terminal}</TerminalFrame>
          ) : (
            <TerminalFrame aside={alone || (elsewhere && !full) ? undefined : "⌘L to leave"}
              action={alone || (elsewhere && !full) ? undefined : <TextAction size="sm" onClick={() => onFullSize(!full)}>{full ? "Show the list" : "Open full size"}</TextAction>}
              foot={<MessageWaiting key={role} pane={pane} delivery={delivery} />}>
              {terminal}
            </TerminalFrame>
          )}
          {!watchOnly && pane.live && pane.reachable !== false && pane.state !== "exited" && <TellField key={role} team={team} role={role} waiting={!!pane.waiting} focus={focusTell} />}
        </div>
        {!full && !watchOnly && !alone && (
          <div className="panel-fold">
            <span className="last">{d?.recent[0] && <><time>{d.recent[0].at}</time> <Recent text={d.recent[0].text} /></>}</span>
            <TextAction size="sm" onClick={() => setDetails(true)}>What {role} did ›</TextAction>
            {fixes.length > 0 && <button type="button" className="assieme" onClick={onActivity}>Assieme: {fixes.length} ›</button>}
          </div>
        )}
        {!full && !watchOnly && !alone && (
          <div className="panel-side">
            <section data-testid="agent-did">
              <h3>What {role} did</h3>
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
      {details && <AgentDetail team={team} role={role} onClose={() => setDetails(false)} onChanged={onChanged} />}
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
