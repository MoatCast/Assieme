// One fix's buttons, on the panel's card, in agent details and on the Board (Paper "agent selected (A)", "paused after a
// fix that didn't work", "action results (states)"). Answers are numbered keys, 1 and 2 answer directly; a reply is a
// text action; "Give it a hint" opens a field that sends the hint and resumes the agent. A button works once.
import { useState, type ReactNode } from "react";
import { agentHint, paneAct, type HeldAnswer, type Pane, type PaneButton } from "./bridge";
import { PLAIN_TEXT, AnswerKeys, Key, TextAction } from "./ui";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e)); // NotAvailableYet carries its plain message

export default function FixButtons({ team, pane, onChanged, onOpenTerminal, more, onSent, onHinted, keys = true }: {
  team: string;
  pane: Pick<Pane, "role" | "fix" | "reachable">;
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

  const sendHint = async () => {
    const text = (hint ?? "").trim();
    if (!text || pending) return;
    setPending(true);
    try {
      const r = await agentHint(team, pane.role, text);
      if (r.ok) {
        setHint(null);
        setNote("");
        onHinted?.(r.at);
      } else setNote(r.detail);
      onChanged();
    } catch (e) {
      setNote(message(e));
    } finally {
      setPending(false);
    }
  };

  if (hint !== null)
    return (
      <div className="fix-hint">
        <input {...PLAIN_TEXT} className="fix-hint-field" autoFocus value={hint} aria-label={`A hint for ${pane.role}`}
          onChange={(e) => setHint(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter") void sendHint(); if (e.key === "Escape") { e.stopPropagation(); setHint(null); } }} />
        <div className="fix-hint-foot">
          <span className="fix-hint-note">Sends the hint and resumes <code>{pane.role}</code>. Assieme keeps checking.</span>
          <TextAction onClick={() => setHint(null)}>Cancel</TextAction>
          <Key kind="primary" disabled={!hint.trim() || pending} onClick={() => void sendHint()}>Send and resume</Key>
        </div>
        {note && <p className="card-note" role="alert">{note}</p>}
      </div>
    );

  return (
    <>
      {note && <p className="card-note" role="alert">{note}</p>}
      <div className="card-buttons">
        {answers.length > 0 && (
          <AnswerKeys answers={answers.map((b) => (b.id === "hint" ? "Give it a hint" : b.label))} keys={keys}
            disabled={pending || pressed === fix?.id} onAnswer={(i) => void press(answers[i])} />
        )}
        {(reply || (pane.reachable !== false && !answers.some((b) => b.id === "hint"))) && (
          <TextAction className="reply" onClick={() => onOpenTerminal(pane.role)}>Write a reply</TextAction>
        )}
        {more}
      </div>
    </>
  );
}
