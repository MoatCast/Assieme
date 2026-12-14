// The bar under an agent's terminal while messages wait for the person's unsent text (Paper "Message waiting: unsent
// text (14 Dec)"), and the line an action shows when its message waits too.
import { useState, type ReactNode } from "react";
import type { Pane } from "./bridge";
import { TextAction } from "./ui";
import { upperFirst } from "./format";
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

export function MessageWaiting({ pane }: { team: string; pane: Pane; onChanged: () => void }): ReactNode {
  const [open, setOpen] = useState(false);
  if (!pane.waiting) return null;
  const { notes, brief } = pane.waiting;
  const many = brief || notes.length > 1;
  const title = brief ? <><code>{pane.role}</code>'s first instructions are waiting</>
    : notes.length > 1 ? `${notes.length} messages are waiting`
    : notes[0].from === "you" ? "Your message is waiting"
    : <>A message from {sender(notes[0].from)} is waiting</>;
  return (
    <div className="message-waiting">
      <div className="message-waiting-bar" role="status">
        <div className="message-waiting-words">
          <span className="message-waiting-title">{title}</span>
          <span>{many ? "They go" : "It goes"} in when you send or clear your text.</span>
        </div>
        {notes.length > 0 && (
          <TextAction aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide" : "Show"} {many ? "messages" : "message"}</TextAction>
        )}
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
