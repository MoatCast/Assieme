// What a fix's row says and offers: what Assieme did, whose messages it holds, and Send now.
import { useState } from "react";
import { heldSendNow, type ActivityRow } from "./bridge";
import { Key, withCode } from "./ui";
import "./FixRow.css";
import { errorText, lowerFirst } from "./format";

/** What Assieme did, said about the agent as "it": "Asked builder-3 to try another way" → "asked it to try another way". */
export function didText(row: ActivityRow) {
  const a = row.agent;
  const t = a ? row.title.split(`${a}'s`).join("its").split(`${a}’s`).join("its").split(a).join("it") : row.title;
  return lowerFirst(t);
}

/** The agent whose routine messages Assieme holds: `held_for`, else named in the row as "sender -> receiver", else the agent
 *  whose panel shows a row it did not send. Null when it can't be told. */
export function heldFor(row: ActivityRow, panel?: string): string | null {
  if (row.action !== "quiet") return null;
  if (row.held_for) return row.held_for;
  const m = /(\S+) -> (\S+)/.exec(`${row.reason} ${row.title}`);
  if (m) return m[2];
  return panel && row.agent !== panel ? panel : null;
}

/** Send now: the messages held for a busy agent go to it at once. Its note stays once none wait. */
export function SendNow({ team, role, waiting, onChanged }: { team: string; role: string; waiting: boolean; onChanged?: () => void }) {
  const [state, setState] = useState<"idle" | "busy" | "sent">("idle");
  const [note, setNote] = useState("");
  const send = async () => {
    setState("busy");
    try {
      const r = await heldSendNow(team, role);
      setState(r.detail ? "idle" : "sent"); // some still wait: it can be tried again
      const sent = r.sent === 1 ? "1 message sent" : `${r.sent} messages sent`;
      setNote(!r.detail ? sent : r.sent ? `${sent}. ${r.detail}` : r.detail);
      onChanged?.();
    } catch (e) {
      setState("idle");
      setNote(errorText(e));
    }
  };
  return (
    <>
      {waiting && state !== "sent" && <Key size="sm" disabled={state === "busy"} onClick={() => void send()}>Send now</Key>}
      {note && <span className="fix-note" role="status">{withCode(note)}</span>}
    </>
  );
}
