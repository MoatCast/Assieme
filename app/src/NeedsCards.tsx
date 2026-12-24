// The card of an agent that needs the person, in its own panel and on Team overview (Paper "Main window": agent selected
// (A), pause card, limits and pauses, Assieme fixing an agent, Needs you: reason line, one card for several agents, usage).
import { useState, type ReactNode } from "react";
import { agentHint, agentStartFresh, fixStop, needsDismiss, paneAct, teamBringBack, teamLeaveStopped, teamMoveKind, teamSwitchBack, type ActivityRow, type CutOffAgent, type CutOffTeam, type Done, type HeldAnswer, type Limit, type Pane, type PaneButton } from "./bridge";
import FixButtons, { AgentReply, equalKeys, faced, ReplyField, ReplySent, useSettling, useUnsent, type Reply, type Sent } from "./FixButtons";
import { didText } from "./FixRow";
import { HeldLine } from "./MessageWaiting";
import { kindName } from "./kinds";
import { AnswerKeys, AssiemeBadge, CheckRow, Key, QuestionCard, Spinner, StatusMark, TextAction, withCode } from "./ui";
import { andList, clock, errorText, lowerFirst, sentence, upperFirst } from "./format";

const WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
const word = (n: number) => WORDS[n] ?? String(n);
const code = (name: string) => `\`${name}\``;
const mins = (s: number | null) => (s === null || s < 60 ? "" : `${Math.round(s / 60)} min`);

/** The card of an agent that needs the person, or that Assieme is helping: a question, a limit, a pause, a stuck agent
 *  or several stopped by one cause. `place`: in the agent's own panel, or on Team overview, where the label names it.
 *  null when it needs no card. */
export function NeedsCard({ team, pane, panes, doing, fixes, place, end, reply, onTerminal, onChanged, onSent, onActed, onHinted, onNote, onOpenFixes, keys, faded }: {
  team: string; pane: Pane; panes: Pane[];
  /** The task it works on, for a question no Board card waits for. */
  doing?: string | null;
  /** Assieme's fix rows for this agent. */
  fixes: ActivityRow[];
  place: "agent" | "team";
  /** At the end of the label's row, such as "Next: tester, 4 min ›". */
  end?: ReactNode;
  /** The reply to a stuck agent, when the caller keeps it. */
  reply?: Reply;
  onTerminal: () => void; onChanged: () => void;
  onSent: (label: string, held?: HeldAnswer) => void; onHinted: (h: Sent) => void; onNote: (text: string) => void;
  /** Another of its buttons went through ("Keep paused", "Don't allow", "Resume"). */
  onActed?: (b: PaneButton) => void;
  /** Settings › Fixes, for "Change this rule"; left out where there are no settings. */
  onOpenFixes?: () => void;
  /** Digits answer; false while another question owns them. */
  keys?: boolean;
  /** Typing goes to the terminal: the answers' numbers are dimmed. */
  faded?: boolean;
}): ReactNode {
  const { role, state, fix } = pane;
  const settling = useSettling(faced(pane)); // here, as a card for a group or another agent starts afresh
  const checking = fixes.find((r) => r.outcome === "checking");
  if (checking && state === "stuck" && !fix?.pause)
    return <AssiemeCard key={`${team}/${role}`} team={team} role={role} row={checking} end={end} replyHere={reply} onTerminal={onTerminal} onChanged={onChanged} />;
  if (!fix) return null;
  const group = checking ? [] : groupOf(panes, pane);
  if (group.length) return <GroupCard key={`${team}/${pane.cause}`} team={team} group={group} end={end} keys={keys} faded={faded} disabled={settling} onChanged={onChanged} />;

  const pause = fix.pause;
  const budget = !pause && fix.budget;
  const buttons = (more?: ReactNode) => (
    // another agent, or another kind of card, never takes over what was pressed or said on this one
    <FixButtons key={`${team}/${role}/${pause ? "pause" : budget ? "limit" : ""}`} team={team} pane={pane} keys={keys} faded={faded} disabled={settling} onChanged={onChanged} onOpenTerminal={onTerminal}
      replyHere={state === "stuck" && !pause ? reply : undefined} onSent={(label, held) => onSent(label, held ?? undefined)} onActed={onActed} onHinted={onHinted} more={more} />
  );
  if (pause)
    return (
      <QuestionCard testId="card" tone="needs" badge={<AssiemeBadge />} label={place === "team" ? `${code(role)} was ${lowerFirst(pausedBy(pause))}` : pausedBy(pause)} end={end} question={fix.text}
        actions={buttons(onOpenFixes && pause.reason && pause.reason !== "nudge" && <TextAction onClick={onOpenFixes}>Change this rule</TextAction>)}>
        {fix.detail && <p className="card-sub">{withCode(fix.detail)}</p>}
      </QuestionCard>
    );
  if (budget) {
    const over = fix.limit != null; // else the pause outlived its limit, and the detail says why it still asks
    const detail = !over && fix.detail && <p className="card-sub">{withCode(fix.detail)}</p>;
    const n = panes.filter((p) => p.fix?.budget === "*").length;
    const all = n === panes.filter((p) => p.live).length;
    return budget === "*"
      ? <QuestionCard testId="card" tone="note" label="Team paused at its daily limit" end={end} actions={buttons()}
          question={over ? `${n < 2 ? `${code(role)} is` : !all ? `${n} agents are` : n === 2 ? "Both agents are" : `All ${n} agents are`} paused until midnight` : fix.text}>{detail}</QuestionCard>
      : <QuestionCard testId="card" tone="note" label="Paused at its daily limit" end={end} actions={buttons()} question={fix.text}>{detail}</QuestionCard>;
  }

  const asking = state === "asking";
  const time = mins(pane.since_s);
  const card = pane.holds ?? doing;
  const holding = card ? `, holding up “${card}”` : "";
  const asksFirst = state === "working" || state === "idle"; // Ask first: the agent itself carries on
  const label = asking ? (place === "team" ? `${code(role)} is waiting for you` : `Asking you${time && ` for ${time}`}`) + holding
    : asksFirst ? "Assieme asks before it fixes this"
    : `${code(role)} ${state === "stuck" ? "looks stuck" : "has work waiting"}${time && ` · ${time}`}`;
  const recommended = asking && !equalKeys(fix) && fix.buttons.find((b) => b.recommended)?.label;
  return (
    <QuestionCard testId="card" tone="needs" label={label} end={end}
      question={asking ? `“${fix.text}”` : !asksFirst && pane.detail ? sentence(pane.detail) : fix.text}
      actions={buttons(!asking && pane.key && <span className="card-end"><NotAProblem team={team} panes={[pane]} onChanged={onChanged} onNote={onNote} /></span>)}>
      {recommended && <p className="card-sub card-rec">Recommended by the agent: <b>{recommended}</b></p>}
      {pane.why && <p className="card-sub card-why">Why: {withCode(pane.why)}</p>}
      {pane.command && <pre className={`card-code${state === "stuck" ? " short" : ""}`}>{pane.command}</pre>}
      {pane.reachable === false && <p className="card-sub">It isn’t in a terminal Assieme can reach, so you answer it there.</p>}
    </QuestionCard>
  );
}

/** Why an agent didn't come back, in the list's few words. */
export const returnReason = ({ problem }: CutOffAgent): string =>
  !problem ? "Can go back to its conversation"
  : problem.why === "conversation" ? "Its conversation was not found"
  : problem.why === "branch" ? "Its copy is on another branch"
  : problem.text;

type ReturnProps = { cut: CutOffTeam; agent: CutOffAgent; end?: ReactNode; onChanged: () => void; onNote: (text: string) => void };
/** Paper "Restart: two agents didn't come back": why one agent of a team that runs again didn't, and what brings it back. */
export function ReturnCard(p: ReturnProps): ReactNode {
  return <Return key={`${p.cut.team}/${p.agent.role}`} {...p} />; // one agent's progress never shows on the next one's card
}

function Return({ cut: { team, cause }, agent: { role, problem }, end, onChanged, onNote }: ReturnProps) {
  const [doing, setDoing] = useState<string | null>(null);
  const run = async (words: string, call: () => Promise<unknown>) => {
    setDoing(words);
    try {
      await call();
      onNote("");
      onChanged();
    } catch (e) {
      onNote(errorText(e));
    } finally {
      setDoing(null);
    }
  };
  const to = problem?.switch;
  const stays = to?.now && to.commits ? ` Its ${to.commits === 1 ? "1 commit stays" : `${to.commits} commits stay`} on ${code(to.now)}.` : "";
  const [key, act] = to ? ["Switch it back", () => run("Switching its copy back…", () => teamSwitchBack(team, role))] as const
    : problem?.fresh ? ["Start it fresh", () => run(`Starting ${code(role)} fresh…`, () => agentStartFresh(team, role))] as const
    : [problem ? "Try again" : "Bring it back", () => run(`Bringing ${code(role)} back…`, () => teamBringBack(team, role))] as const;
  return (
    <QuestionCard testId="card" tone="needs" label={`${code(role)} didn’t come back${cause === "mac_restart" ? " after the restart" : ""}`} end={end}
      question={to ? (to.now ? `Its copy is on the branch ${code(to.now)}.` : "Its copy is on no branch.")
        : problem?.why === "conversation" ? "Its conversation was not found."
        : problem?.text ?? "It can go back to its conversation."}
      actions={<>
        <Key kind="primary" disabled={doing !== null} onClick={() => void act()}>{key}</Key>
        <TextAction disabled={doing !== null} onClick={() => void run("", () => teamLeaveStopped(team, role))}>Leave it stopped</TextAction>
      </>}>
      {to && <p className="card-sub">{withCode(`Assieme can switch it back to ${code(to.own)} and start it. Its unsaved edits are kept.${stays}`)}</p>}
      {doing && <CheckRow state="running">{doing}</CheckRow>}
    </QuestionCard>
  );
}

const RULES = { high_tokens: "high token use", keeps_acting: "it kept working after a failure it can’t fix" } as const;
/** The pause card's label: Assieme's own pause after a suggestion, or what the rule that paused it saw (Paper "pause card"). */
const pausedBy = (p: { at: string; reason?: string }) => {
  const rule = RULES[p.reason as keyof typeof RULES];
  return rule ? `Paused at ${p.at}: ${rule}` : `Paused by Assieme at ${p.at}: no progress after a suggestion`;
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
function AssiemeCard({ team, role, row, end, replyHere, onTerminal, onChanged }: {
  team: string; role: string; row: ActivityRow; end?: ReactNode; replyHere?: Reply; onTerminal: () => void; onChanged: () => void;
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
    <QuestionCard testId="card" tone="assieme" badge={<AssiemeBadge />} label={`Assieme is helping it. Started on its own at ${row.at}`} end={end} question={problem(row)}
      actions={<>
        <TextAction disabled={stopping} onClick={() => void stop()}>Stop the fix</TextAction>
        <TextAction className="reply" onClick={() => (replyHere ? replyHere.setDraft(replyHere.draft ?? "") : onTerminal())}>Write a reply</TextAction>
        <span className="card-aside">
          {row.sent && !shown && <TextAction size="sm" align="end" onClick={() => setShown(true)}>Show the message Assieme sent ›</TextAction>}
          {row.check_until && <small>Assieme keeps checking until {row.check_until} after you reply.</small>}
        </span>
      </>}
      more={replyHere && replyHere.draft !== null ? <AgentReply team={team} role={role} replyHere={replyHere} />
        : replyHere?.last && <ReplySent {...replyHere.last} role={role} />}>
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
    </QuestionCard>
  );
}

/** In Needs you with a question or a suggestion of its own (not a pause, not a daily limit). */
const needsYou = (p: Pane) => ["asking", "stuck", "waiting"].includes(p.state) && !!p.fix && !p.fix.budget && !p.fix.pause;

/** The agents stopped by the same cause as `pane`, itself first; one alone is no group. */
export function groupOf(panes: Pane[], pane: Pane): Pane[] {
  if (!needsYou(pane) || !pane.cause) return [];
  const all = [pane, ...panes.filter((p) => p.role !== pane.role && needsYou(p) && p.cause === pane.cause)];
  return all.length > 1 ? all : [];
}

/** Not a problem: closes the entry and keeps the owner's label. Only this click counts as one. */
export function NotAProblem({ team, panes, onChanged, onNote }: {
  team: string; panes: Pane[]; onChanged: () => void; onNote: (note: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  const keyed = panes.filter((p) => p.key);
  if (!keyed.length) return null;
  const close = async () => {
    setBusy(true);
    try {
      const got = await Promise.all(keyed.map((p) => needsDismiss(team, p.role, p.key!)));
      onNote(got.find((r) => !r.ok)?.detail ?? "");
      onChanged();
    } catch (e) {
      onNote(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return <TextAction className="soft" disabled={busy} onClick={() => void close()}>Not a problem</TextAction>;
}

/** Paper "4 agents stopped for one reason": one answer and one reply go to every agent in the group. */
export function GroupCard({ team, group, end, keys = true, faded, disabled = false, onChanged }: { team: string; group: Pane[]; end?: ReactNode; keys?: boolean; faded?: boolean; disabled?: boolean; onChanged: () => void }) {
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<(Pick<Sent, "waiting"> & { label: string }) | null>(null);
  // The agents the reply is for, held while it is open: one that joins or leaves meanwhile never empties the field.
  const now = group.map((p) => p.role).sort().join(" ");
  const [roles, setRoles] = useState(now);
  const [draft, setDraft, restored] = useUnsent(team, roles, "group");
  if (draft === null && roles !== now) setRoles(now);
  const [replied, setReplied] = useState<Sent | null>(null);
  const n = group.length;
  const first = group[0];
  const kinds = new Set(group.map((p) => p.agent));
  const kind = kinds.size === 1 ? `${kindName(first.agent)} ` : "";
  const oldest = Math.max(...group.map((p) => p.since_s ?? 0));
  const since = oldest ? ` · since ${clock(new Date(Date.now() - oldest * 1000))}` : "";
  const shared = first.fix!.buttons.find((b) => b.kind !== "reply" && b.kind !== "deny" && b.id !== "hint");
  const deny = first.fix!.buttons.find((b) => b.kind === "deny");
  const all = n === 2 ? "both" : `all ${word(n)}`;

  const press = async (shared: PaneButton) => {
    setBusy(true);
    try {
      const got = await Promise.all(group.map((p) => {
        const b = p.fix?.buttons.find((x) => x.label === shared.label);
        return b ? paneAct({ team, role: p.role, fix: p.fix!.id, button: b.id }) : Promise.resolve<Done>({ ok: false, detail: `${p.role} has no “${shared.label}”.` });
      }));
      const bad = got.find((r) => !r.ok);
      setNote(bad?.detail ?? "");
      if (!bad) setDone({ label: shared.label, waiting: got.some((r) => r.waiting) });
      onChanged();
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const sendAll = async (text: string) => {
    const got = await Promise.all(group.map((p) => agentHint(team, p.role, text)));
    const bad = got.find((r) => !r.ok);
    return bad ?? got.find((r) => r.waiting) ?? got[0];
  };

  const answers = [shared, deny].filter((b) => b !== undefined);
  return (
    <QuestionCard testId="card" tone="needs" label={`${n} agents stopped for one reason${since}`} end={end} question={sentence(`${n} ${kind}agents ${first.cause}`)}
      actions={draft === null && <>
        {!done && answers.length > 0 && <AnswerKeys answers={answers.map((b) => b.label)} disabled={busy || disabled} ask={first.fix!.ask ?? "question"} keys={keys && !deny} faded={faded}
          recommended={shared?.recommended && !equalKeys(first.fix) ? 0 : undefined} onAnswer={(i) => void press(answers[i])} />}
        <TextAction className="reply" onClick={() => setDraft("")}>Write one reply to {all}</TextAction>
        {!deny && <span className="card-end"><NotAProblem team={team} panes={group} onChanged={onChanged} onNote={setNote} /></span>}
      </>}
      more={draft !== null && (
        <ReplyField reply team={team} role={first.role} draft={draft} restored={restored} onDraft={setDraft} send={sendAll} label={<>Sends your reply to {all} as if typed in their terminals.</>}
          onCancel={() => setDraft(null)} onSent={(s) => { setDraft(null); setReplied(s); onChanged(); }} />
      )}>
      <p className="card-sub">{withCode(andList(group.map((p) => code(p.role))))} each stopped the same way. One answer goes to {all}.</p>
      {note && <p className="card-note" role="alert">{note}</p>}
      {done && (done.waiting ? <HeldLine /> : <CheckRow state="done">Sent “{done.label}” to {all}</CheckRow>)}
      {replied && (replied.waiting ? <HeldLine /> : <p className="reply-sent" role="status"><StatusMark state="done" />Sent your reply to {all} at {replied.at}.</p>)}
    </QuestionCard>
  );
}

const KEEP = (kind: string, l: Limit) => `assieme.usage.keep.${kind}.${l.resets_at ?? ""}`;
/** Warn from this share of a plan's limit. */
export const WARN_AT = 80;

/** Paper usage card: a plan near its limit, the agents on it, and moving their remaining work to Claude Code. */
export function UsageCard({ team, pane, panes, limits, onChanged }: {
  team: string; pane: Pane; panes: Pane[]; limits: Record<string, Limit>; onChanged: () => void;
}) {
  const kind = pane.agent;
  const l = limits[kind];
  const [kept, setKept] = useState(() => !!l && localStorage.getItem(KEEP(kind, l)) === "1");
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [note, setNote] = useState("");
  if (!l || l.reached || l.used == null || l.used < WARN_AT || kept) return null;
  const on = panes.filter((p) => p.agent === kind && p.live && p.state !== "exited" && p.state !== "at-limit");
  if (!on.length) return null;
  const name = kindName(kind);
  const n = on.length;
  const resets = l.resets_at ? ` · resets at ${clock(new Date(l.resets_at * 1000))}` : "";
  const left = l.per_hour && l.per_hour > 0 ? ((100 - l.used) / l.per_hour) * 60 : null;
  const rate = left == null ? "" : left < 120 ? ` At today’s rate it runs out in about ${Math.max(1, Math.round(left))} min.`
    : ` At today’s rate it runs out in about ${Math.round(left / 60)} hours.`;
  const move = async () => {
    setState("busy");
    try {
      const r = await teamMoveKind(team, kind);
      setNote(r.ok ? "" : r.detail);
      setState(r.ok ? "done" : "idle");
      onChanged();
    } catch (e) {
      setNote(errorText(e));
      setState("idle");
    }
  };
  const keep = () => {
    localStorage.setItem(KEEP(kind, l), "1");
    setKept(true);
  };
  return (
    <QuestionCard testId="usage" tone="note" label={`${name} plan at ${Math.round(l.used)}%${resets}`}
      question={n === 1 ? `${code(on[0].role)} may stop mid-change.` : `${n} agents on the ${name} plan may stop mid-change.`}
      actions={state === "idle" && <>
        {kind !== "claude" && <Key kind="primary" onClick={() => void move()}>Move remaining work to Claude Code</Key>}
        <TextAction onClick={keep}>Keep going on {name}</TextAction>
      </>}>
      <p className="card-sub">{withCode(andList(on.map((p) => code(p.role))))} {n === 1 ? "uses" : "use"} it.{rate}</p>
      {note && <p className="card-note" role="alert">{note}</p>}
      {state === "busy" && <CheckRow state="running">Moving the remaining work to Claude Code…</CheckRow>}
      {state === "done" && <CheckRow state="done">Moved to Claude Code. Each carries on in its own copy</CheckRow>}
    </QuestionCard>
  );
}
