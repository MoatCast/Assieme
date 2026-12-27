// One fix's buttons, on the panel's card, in agent details and on the Board (Paper "agent selected (A)", "paused after a
// fix that didn't work", "action results (states)"). Answers are numbered keys, 1 and 2 answer directly; a reply is a
// text action; "Give it a hint" opens a field that sends the hint and resumes the agent. A button works once.
import { useEffect, useState, useSyncExternalStore, type ReactNode } from "react";
import { agentHint, needsDismiss, paneAct, type Done, type HeldAnswer, type Pane, type PaneButton } from "./bridge";
import { PLAIN_TEXT, AnswerKeys, IconButton, Key, StatusMark, TextAction } from "./ui";
import { errorText } from "./format";
import { HeldLine } from "./MessageWaiting";


/** How long answers that arrive late, or replace others, stay dead to clicks and digits. */
export const LATE_MS = 600;

type Faced = Pick<Pane, "role" | "fix"> & Partial<Pick<Pane, "state" | "key" | "asks_permission">>;
/** A problem, not a question: its text counts minutes ("silent 25 min"), and with it the fix's id. */
const ticks = (p: Faced) => !!p.state && p.state !== "asking";
/** What the person faces, for `useSettling`: another question or problem is another value, a later minute is not. */
export const faced = (p: Faced) => !p.fix ? "" : ticks(p) ? JSON.stringify([p.role, p.key, p.fix.buttons.map((b) => b.label)]) : p.fix.id;

/** True for a moment after what is on screen (`now`, see `faced`; "" for none) took another one's place: a key pressed
 *  for the last one must not answer it unseen. */
export function useSettling(now: string) {
  const [ready, setReady] = useState(now);
  useEffect(() => {
    const t = setTimeout(() => setReady(now), LATE_MS);
    return () => clearTimeout(t);
  }, [now]);
  return ready !== "" && ready !== now;
}

/** A reply to a stuck agent: the draft (null: no field open) and when the last one went. The panel holds it, so the
 *  words stay when the card under them changes. */
export type Reply = { draft: string | null; setDraft: (d: string | null) => void; /** Kept from an earlier visit. */ restored: boolean; last: Sent | null; sent: (s: Sent) => void };
/** When a message went, or that it waits for the person's unsent text. */
export type Sent = { at: string; waiting?: boolean };

/** By team, agent (or the agents of a group) and field; a window has its own, until it closes. */
export const unsent = new Map<string, string>();
const watchers = new Set<() => void>();
function watchUnsent(changed: () => void) {
  watchers.add(changed);
  return () => { watchers.delete(changed); };
}

/** What the person typed for one agent of one team and hasn't sent. It outlives the field, which goes when another agent
 *  or view opens. null: no field open; one left empty is closed when the person comes back. `restored`: the words are from an
 *  earlier visit, and the person hasn't touched them since. */
export function useUnsent(team: string, role: string, field: "reply" | "hint" | "group") {
  const key = JSON.stringify([team, role, field]);
  const kept = useSyncExternalStore(watchUnsent, () => unsent.get(key));
  const [open, setOpen] = useState(false);
  const set = (text: string | null) => {
    setOpen(text !== null);
    if (text) unsent.set(key, text);
    else unsent.delete(key);
    watchers.forEach((changed) => changed());
  };
  return [kept ?? (open ? "" : null), set, !open] as const;
}

/** Whether a card can own the digits: an agent's ordinary question with answers to number. */
export const takesDigits = (fix: Pane["fix"]) =>
  !!fix && (fix.ask ?? "question") === "question" && fix.buttons.some((b) => b.kind !== "reply" && b.kind !== "deny");

/** A permission or sandbox request: its answers weigh the same, and no digit gives one (Paper, 23 Dec). */
export const equalKeys = (fix: Pane["fix"]) => fix?.ask === "permission" || fix?.ask === "sandbox";

export default function FixButtons({ team, pane, onChanged, onOpenTerminal, more, onSent, onActed, onHinted, replyHere, keys = true, faded, disabled = false }: {
  team: string;
  pane: Faced & Pick<Pane, "reachable">;
  /** Write a reply opens a field here (a stuck agent: no question on screen to answer in its terminal). */
  replyHere?: Reply;
  onChanged: () => void;
  onOpenTerminal: (role: string) => void;
  /** Shown after the buttons. */
  more?: ReactNode;
  /** An answer went through: the panel says what was sent, with Undo while it is held. */
  onSent?: (label: string, held: HeldAnswer | null) => void;
  /** Another button went through, such as "Keep paused" or "Don't allow". */
  onActed?: (b: PaneButton) => void;
  /** A hint went through: "Sent your hint at 14:36". */
  onHinted?: (s: Sent) => void;
  /** Digits 1, 2… answer; false where another question on screen owns them. */
  keys?: boolean;
  /** Typing goes to the terminal, which gets the digits: the numbers are dimmed. */
  faded?: boolean;
  /** No answer goes yet: the card has just taken another one's place. */
  disabled?: boolean;
}) {
  const [pending, setPending] = useState(false);
  const [pressed, setPressed] = useState<string | null>(null);
  const [held, setHeld] = useState(false); // the message of the button pressed waits for the person's unsent text
  const [note, setNote] = useState("");
  const [hint, setHint, restored] = useUnsent(team, pane.role, "hint");
  const fix = pane.fix;
  const buttons = fix?.buttons ?? [];
  const done = !!fix && pressed === fix.id && !fix.failed; // an answer that never arrived can be given again
  const reply = buttons.find((b) => b.kind === "reply" && b.id !== "hint");
  const resume = buttons.some((b) => b.id === "split") ? buttons.find((b) => b.id === "resume") : undefined; // the quiet way out, beside Ask planner
  const deny = buttons.filter((b) => b.kind === "deny"); // last of the answers, whatever order they came in
  const answers = [...buttons.filter((b) => (b.kind !== "reply" || b.id === "hint") && b.kind !== "deny" && b !== resume), ...deny];
  // Answers that arrive after the card (the model suggests them a few seconds late) go after the buttons already there, and
  // answer nothing for a moment, so a click aimed at Write a reply never lands on one (bug 68).
  // Per question, by its text, as the id also changes when answers join it; per problem, by its key.
  const about = ticks(pane) ? pane.key : fix?.text;
  const [first, setFirst] = useState({ about, count: answers.length });
  if (first.about !== about) setFirst({ about, count: answers.length });
  const late = first.count === 0 && answers.length > 0;
  const settling = useSettling(fix ? `${faced(pane)}/${late}` : "") || disabled;

  const press = async (b: PaneButton) => {
    if (b.id === "hint") return setHint("");
    if (!fix || done || pending) return;
    setPending(true);
    try {
      const r = await paneAct({ team, role: pane.role, fix: fix.id, button: b.id });
      setNote(r.ok ? "" : r.detail);
      if (r.ok) {
        setPressed(fix.id);
        setHeld(!!r.waiting);
        if (b.kind === "answer" || b.kind === "menu") onSent?.(b.label, r.held ?? null);
        else onActed?.(b);
      }
      onChanged();
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setPending(false);
    }
  };

  if (hint !== null && buttons.some((b) => b.id === "hint")) // kept words never cover a question asked since
    return <ReplyField team={team} role={pane.role} draft={hint} restored={restored} onDraft={setHint} onCancel={() => setHint(null)} onSent={(s) => { setHint(null); onHinted?.(s); onChanged(); }} />;
  if (replyHere && replyHere.draft !== null) return <AgentReply team={team} role={pane.role} replyHere={replyHere} />;

  const rec = equalKeys(fix) ? -1 : answers.findIndex((b) => b.recommended || b.id === "hint"); // the agent's, or the next step Assieme recommends: the one ivory key
  const keysEl = answers.length > 0 && (
    <AnswerKeys answers={answers.map((b) => (b.id === "hint" ? "Give it a hint" : b.label))} keys={keys && !deny.length} faded={faded}
      ask={fix?.ask ?? "question"} recommended={rec >= 0 ? rec : undefined}
      disabled={pending || done || settling} onAnswer={(i) => void press(answers[i])} />
  );
  return (
    <>
      {replyHere?.last && <ReplySent {...replyHere.last} role={pane.role} />}
      {held && pressed === fix?.id && <HeldLine />}
      {(note || fix?.failed) && <p className="card-note" role="alert">{note || fix?.failed}</p>}
      <div className="card-buttons">
        {!late && keysEl}
        {resume && <TextAction disabled={pending || done || settling} onClick={() => void press(resume)}>{resume.label}</TextAction>}
        {!fix?.budget && !resume && (reply || (pane.reachable !== false && !answers.some((b) => b.id === "hint"))) && (
          <WriteReply icon={answers.length > 0 && !late} onClick={() => (replyHere ? replyHere.setDraft("") : onOpenTerminal(pane.role))} />
        )}
        {late && keysEl}
        <Dismiss team={team} pane={pane} disabled={pending || done || settling} onChanged={onChanged} onNote={setNote} />
        {!deny.length && more}
      </div>
    </>
  );
}

/** Write a reply: an icon beside answer keys, in words where it is the only way to answer. */
export const WriteReply = ({ icon, onClick }: { icon: boolean; onClick: () => void }) => (icon
  ? <IconButton icon="reply" lg className="reply" title="Write a reply" onClick={onClick} />
  : <TextAction className="reply" onClick={onClick}>Write a reply</TextAction>);

/** Closes an agent's question and sends no answer; its next question shows again. Not on a permission request, whose "Don't allow" does that. */
export function Dismiss({ team, pane, disabled, onChanged, onNote }: {
  team: string; pane: Faced; disabled?: boolean; onChanged: () => void; onNote: (note: string) => void;
}) {
  const [busy, setBusy] = useState(false);
  if (pane.state !== "asking" || !pane.key || pane.asks_permission || (pane.fix?.ask ?? "question") !== "question") return null;
  const dismiss = async () => {
    setBusy(true);
    try {
      const r = await needsDismiss(team, pane.role, pane.key!, true);
      onNote(r.ok ? "" : r.detail);
      onChanged();
    } catch (e) {
      onNote(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  return <IconButton icon="close" lg aria-label="Dismiss" title="Dismiss" disabled={disabled || busy} onClick={() => void dismiss()} />;
}

/** `role`: the agent was stuck, so the reply set it going again. */
export const ReplySent = ({ at, waiting, role }: Sent & { role?: string }) => (waiting ? <HeldLine />
  : <p className="reply-sent" role="status"><StatusMark state="done" /><span>Sent your reply at {at}.{role && <> <code>{role}</code> is working again</>}</span></p>);

export const AgentReply = ({ team, role, replyHere: r }: { team: string; role: string; replyHere: Reply }) => (
  <ReplyField reply team={team} role={role} draft={r.draft ?? ""} restored={r.restored} onDraft={r.setDraft} onCancel={() => r.setDraft(null)} onSent={r.sent} />
);

/** Paper "action results": Give it a hint (a paused agent), and Write a reply (a stuck agent). Both go through
 *  agent.hint, which types the text into the agent's terminal and lets a paused agent carry on. */
export function ReplyField({ team, role, reply = false, draft, restored = false, onDraft, onSent, onCancel, send: sendTo, label }: {
  team: string;
  role: string;
  reply?: boolean;
  /** Sends to several agents at once (one reply to a group): the default sends to `role`. */
  send?: (text: string) => Promise<Done & { at: string }>;
  /** The note beside Cancel, in place of the one for `role`. */
  label?: ReactNode;
  /** The words, when the caller keeps them. */
  draft?: string;
  /** The words are from an earlier visit: the field leaves the focus where it is, or a Return meant for the list would send them. */
  restored?: boolean;
  onDraft?: (text: string) => void;
  onSent: (s: Sent) => void;
  onCancel: () => void;
}) {
  const [own, setOwn] = useState("");
  const text = draft ?? own;
  const setText = onDraft ?? setOwn;
  const [pending, setPending] = useState(false);
  const [note, setNote] = useState("");
  const send = async () => {
    if (!text.trim() || pending) return;
    setPending(true);
    try {
      const r = await (sendTo ?? ((t: string) => agentHint(team, role, t)))(text.trim());
      if (r.ok) onSent(r);
      else setNote(r.detail);
    } catch (e) {
      setNote(errorText(e));
    } finally {
      setPending(false);
    }
  };
  return (
    <div className="fix-hint">
      <input {...PLAIN_TEXT} className="fix-hint-field" autoFocus={!restored} value={text} aria-label={reply ? `A reply to ${role}` : `A hint for ${role}`}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter") void send(); if (e.key === "Escape") { e.stopPropagation(); onCancel(); } }} />
      <div className="fix-hint-foot">
        <span className="fix-hint-note">{label ?? (reply ? <>Sends your reply to <code>{role}</code> as if typed in its terminal.</>
          : <>Sends the hint and resumes <code>{role}</code>. Assieme keeps checking.</>)}</span>
        <TextAction onClick={onCancel}>Cancel</TextAction>
        <Key kind="primary" disabled={!text.trim() || pending} onClick={() => void send()}>{reply ? "Send" : "Send and resume"}</Key>
      </div>
      {note && <p className="card-note" role="alert">{note}</p>}
    </div>
  );
}
