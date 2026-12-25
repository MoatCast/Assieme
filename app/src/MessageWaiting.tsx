// The bar under an agent's terminal while messages wait for the person's unsent text (Paper "Message waiting: unsent
// text (14 Dec)"), and the line an action shows when its message waits too.
import { useEffect, useState, type ReactNode } from "react";
import { heldSendNow, type Pane, type SentNow } from "./bridge";
import { Key, TextAction, withCode } from "./ui";
import { errorText, upperFirst } from "./format";
import "./MessageWaiting.css";

/** What an action says when its message waits: the brain's own words (`quiet::HELD_APP`). */
export const HELD = "Held: goes in once the prompt is empty.";
export const HeldLine = () => <p className="held-line" role="status">{HELD}</p>;

/** Senders that are no agent: never set in code. */
const PLAIN = ["you", "the board", "your assistant", "Assieme"];
/** A terminal without a role: its address (the core's `id_shaped`), or "asm" from outside any terminal. */
const TERMINAL = /^(asm|t[1-9][0-9bcdfghjkmnpqrstvwxyz]*)$/;
const sender = (from: string): ReactNode =>
  TERMINAL.test(from) ? "another terminal" : PLAIN.includes(from) ? from : <code>{from}</code>;
const first = (name: ReactNode) => (typeof name === "string" ? upperFirst(name) : name);

/** What "Deliver now, keep my text" says once messages went in. */
export const deliveredLine = ({ sent, at, text }: SentNow) => {
  const yours = text === "back" ? " Your text is back in the prompt."
    // Codex keeps the delivered messages in its history too, above the person's text.
    : text === "history" ? (sent === 1 ? " Press ↑ twice in the prompt for your text." : " Press ↑ in the prompt until your text is back.") : "";
  return `Delivered at ${at}.${yours}`;
};

/** "Deliver now, keep my text", for its button and for ⌘⇧M: one at a time, its result shown in the bar for 10 s. `say` is for VoiceOver. */
export function useDelivery(team: string | null, say: (line: string) => void, onChanged: () => void) {
  const [now, setNow] = useState<{ team: string; role: string; busy: boolean; line: string; detail: string } | null>(null);
  useEffect(() => {
    if (!now || now.busy) return;
    const t = setTimeout(() => setNow(null), 10_000);
    return () => clearTimeout(t);
  }, [now]);
  const deliver = async (role: string) => {
    if (!team || now?.busy) return;
    say(""); // the same line twice is said twice
    setNow({ team, role, busy: true, line: "", detail: "" });
    try {
      const r = await heldSendNow(team, role);
      const line = r.sent ? deliveredLine(r) : r.detail ? "" : "No messages are waiting.";
      setNow({ team, role, busy: false, line, detail: r.detail });
      say(line);
      onChanged();
    } catch (e) {
      setNow({ team, role, busy: false, line: "", detail: errorText(e) });
    }
  };
  return { deliver, busy: !!now?.busy, done: now && !now.busy && now.team === team ? now : null };
}
export type Delivery = ReturnType<typeof useDelivery>;

export function MessageWaiting({ pane, delivery }: { pane: Pane; delivery: Delivery }): ReactNode {
  const [open, setOpen] = useState(false);
  const done = delivery.done?.role === pane.role ? delivery.done : null;
  const why = done?.detail && <span role="alert">{withCode(done.detail)}</span>;
  // No role="status" around a result: the window says the line, and the alert says itself.
  if (done && (done.line || !pane.waiting)) return (
    <div className="message-waiting">
      <div className="message-waiting-bar">
        <div className="message-waiting-words">{done.line && <span className="message-waiting-title">{done.line}</span>}{why}</div>
      </div>
    </div>
  );
  if (!pane.waiting) return null;
  const { notes, brief } = pane.waiting;
  const asking = pane.state === "asking"; // the core types no message into its question
  const many = brief || notes.length > 1;
  const title = brief ? <><code>{pane.role}</code>'s first instructions are waiting</>
    : notes.length > 1 ? `${notes.length} messages are waiting`
    : notes[0].from === "you" ? "Your message is waiting"
    : <>A message from {sender(notes[0].from)} is waiting</>;
  return (
    <div className="message-waiting">
      <div className="message-waiting-bar" role={done ? undefined : "status"}>
        <div className="message-waiting-words">
          <span className="message-waiting-title">{title}</span>
          {why || <span>{many ? "They go" : "It goes"} in {asking ? <>after you answer <code>{pane.role}</code>'s question.</> : "when you send or clear your text."}</span>}
        </div>
        <div className="message-waiting-actions">
          {notes.length > 0 && (
            <TextAction aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide" : "Show"} {many ? "messages" : "message"}</TextAction>
          )}
          {!asking && (pane.agent === "claude" || pane.agent === "codex") && (
            <Key size="sm" disabled={delivery.busy} onClick={() => void delivery.deliver(pane.role)}>Deliver now, keep my text</Key>
          )}
        </div>
      </div>
      {open && notes.length > 0 && (
        <ul className="message-waiting-list" tabIndex={0}>
          {notes.map((n, i) => (
            <li key={i}><span className="message-waiting-from">{first(sender(n.from))} {n.at}</span><p>{n.text}</p></li>
          ))}
        </ul>
      )}
    </div>
  );
}
