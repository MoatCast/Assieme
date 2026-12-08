// One fix's buttons, on the panel's card, in agent details and on the Board (Paper "agent selected (A)", "paused after a
// fix that didn't work", "action results (states)"). Answers are numbered keys, 1 and 2 answer directly; a reply is a
// text action; "Give it a hint" opens a field that sends the hint and resumes the agent. A button works once.
import { useState, type ReactNode } from "react";
import { agentHint, paneAct, type HeldAnswer, type Pane, type PaneButton } from "./bridge";
import { PLAIN_TEXT, AnswerKeys, Key, TextAction } from "./ui";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e)); // NotAvailableYet carries its plain message

export default function FixButtons({ team, pane, onChanged, onOpenTerminal, more, onSent, onHinted, replyField = false, keys = true }: {
  team: string;
  pane: Pick<Pane, "role" | "fix" | "reachable">;
  /** Write a reply opens a field here (a stuck agent: no question on screen to answer in its terminal). */
  replyField?: boolean;
  onChanged: () => void;
  onOpenTerminal: (role: string) => void;
  /** Shown after the buttons. */
  more?: ReactNode;
  /** An answer went through: the panel says what was sent, with Undo while it is held. */
  onSent?: (label: string, held: HeldAnswer | null) => void;
  /** A hint went through: "Sent your hint at 14:36". */
  onHinted?: (at: string) => void;
  /** Digits 1, 2… answer; false where another question on screen owns them. */
  keys?: boolean;
}) {
  const [pending, setPending] = useState(false);
  const [pressed, setPressed] = useState<string | null>(null);
  const [note, setNote] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [replying, setReplying] = useState(false);
  const [replied, setReplied] = useState<string | null>(null);
  const fix = pane.fix;
  const buttons = fix?.buttons ?? [];
  const reply = buttons.find((b) => b.kind === "reply" && b.id !== "hint");
  const answers = buttons.filter((b) => b.kind !== "reply" || b.id === "hint");

  const press = async (b: PaneButton) => {
    if (b.id === "hint") return setHint("");
    if (!fix || pressed === fix.id || pending) return;
    setPending(true);
    try {
      const r = await paneAct({ team, role: pane.role, fix: fix.id, button: b.id });
      setNote(r.ok ? "" : r.detail);
      if (r.ok) {
        setPressed(fix.id);
        if (b.kind === "answer" || b.kind === "menu") onSent?.(b.label, r.held ?? null);
      }
      onChanged();
    } catch (e) {
      setNote(message(e));
    } finally {
      setPending(false);
    }
  };

  if (hint !== null)
    return <ReplyField team={team} role={pane.role} onCancel={() => setHint(null)} onSent={(at) => { setHint(null); onHinted?.(at); onChanged(); }} />;
  if (replied) return <p className="panel-said sent" role="status"><span className="ok">✓ Sent your reply at {replied}. <code>{pane.role}</code> is working again</span></p>;
  if (replying) return <ReplyField reply team={team} role={pane.role} onCancel={() => setReplying(false)} onSent={(at) => { setReplied(at); onChanged(); }} />;

  return (
    <>
      {note && <p className="card-note" role="alert">{note}</p>}
      <div className="card-buttons">
        {answers.length > 0 && (
          <AnswerKeys answers={answers.map((b) => (b.id === "hint" ? "Give it a hint" : b.label))} keys={keys}
            disabled={pending || pressed === fix?.id} onAnswer={(i) => void press(answers[i])} />
        )}
        {(reply || (pane.reachable !== false && !answers.some((b) => b.id === "hint"))) && (
          <TextAction className="reply" onClick={() => (replyField ? setReplying(true) : onOpenTerminal(pane.role))}>Write a reply</TextAction>
        )}
        {more}
      </div>
    </>
  );
}

/** Paper "action results": Give it a hint (a paused agent), and Write a reply (a stuck agent). Both go through
 *  agent.hint, which types the text into the agent's terminal and lets a paused agent carry on. */
export function ReplyField({ team, role, reply = false, onSent, onCancel }: {
  team: string;
  role: string;
  reply?: boolean;
  onSent: (at: string) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState("");
  const [pending, setPending] = useState(false);
  const [note, setNote] = useState("");
  const send = async () => {
    if (!text.trim() || pending) return;
    setPending(true);
    try {
      const r = await agentHint(team, role, text.trim());
      if (r.ok) onSent(r.at);
      else setNote(r.detail);
    } catch (e) {
      setNote(message(e));
    } finally {
      setPending(false);
    }
  };
  return (
    <div className="fix-hint">
      <input {...PLAIN_TEXT} className="fix-hint-field" autoFocus value={text} aria-label={reply ? `A reply to ${role}` : `A hint for ${role}`}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Enter") void send(); if (e.key === "Escape") { e.stopPropagation(); onCancel(); } }} />
      <div className="fix-hint-foot">
        <span className="fix-hint-note">{reply ? <>Sends your reply to <code>{role}</code> as if typed in its terminal.</>
          : <>Sends the hint and resumes <code>{role}</code>. Assieme keeps checking.</>}</span>
        <TextAction onClick={onCancel}>Cancel</TextAction>
        <Key kind="primary" disabled={!text.trim() || pending} onClick={() => void send()}>{reply ? "Send" : "Send and resume"}</Key>
      </div>
      {note && <p className="card-note" role="alert">{note}</p>}
    </div>
  );
}
