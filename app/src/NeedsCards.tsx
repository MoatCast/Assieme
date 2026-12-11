// Needs you pieces of the agent panel (Paper "Main window": Needs you: reason line, Not a problem, one card for several
// agents, usage, 11 Dec): Not a problem, one card for agents stopped by one cause, and the plan usage warning.
import { useState } from "react";
import { agentHint, needsDismiss, paneAct, teamMoveKind, type Limit, type Pane } from "./bridge";
import { ReplyField } from "./FixButtons";
import { kindName } from "./kinds";
import { AnswerKeys, CheckRow, Key, TextAction } from "./ui";

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
const hhmm = (d: Date) => `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
const WORDS = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
const word = (n: number) => WORDS[n] ?? String(n);
/** "a, b and c". */
export const andList = (xs: string[]) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`);
/** A sentence whose `quoted` parts are commands, set in code. */
export const withCode = (text: string) => text.split("`").map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
const sentence = (s: string) => (/[.!?”]$/.test(s) ? s : `${s}.`);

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
      onNote(message(e));
    } finally {
      setBusy(false);
    }
  };
  return <TextAction className="soft" disabled={busy} onClick={() => void close()}>Not a problem</TextAction>;
}

/** Paper "4 agents stopped for one reason": one answer and one reply go to every agent in the group. */
export function GroupCard({ team, group, onChanged }: { team: string; group: Pane[]; onChanged: () => void }) {
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<string | null>(null);
  const [replying, setReplying] = useState(false);
  const [repliedAt, setRepliedAt] = useState<string | null>(null);
  const n = group.length;
  const first = group[0];
  const kinds = new Set(group.map((p) => p.agent));
  const kind = kinds.size === 1 ? `${kindName(first.agent)} ` : "";
  const oldest = Math.max(...group.map((p) => p.since_s ?? 0));
  const since = oldest ? ` · since ${hhmm(new Date(Date.now() - oldest * 1000))}` : "";
  const shared = first.fix!.buttons.find((b) => b.kind !== "reply" && b.id !== "hint");
  const all = n === 2 ? "both" : `all ${word(n)}`;

  const press = async () => {
    if (!shared) return;
    setBusy(true);
    try {
      const got = await Promise.all(group.map((p) => {
        const b = p.fix?.buttons.find((x) => x.label === shared.label);
        return b ? paneAct({ team, role: p.role, fix: p.fix!.id, button: b.id }) : Promise.resolve({ ok: false, detail: `${p.role} has no “${shared.label}”.` });
      }));
      const bad = got.find((r) => !r.ok);
      setNote(bad?.detail ?? "");
      if (!bad) setDone(shared.label);
      onChanged();
    } catch (e) {
      setNote(message(e));
    } finally {
      setBusy(false);
    }
  };
  const sendAll = async (text: string) => {
    const got = await Promise.all(group.map((p) => agentHint(team, p.role, text)));
    const bad = got.find((r) => !r.ok);
    return bad ?? got[0];
  };

  return (
    <div className="panel-card needs" data-testid="card" data-card>
      <div className="card-who needs"><i className="card-dot" /><span>{n} agents stopped for one reason{since}</span></div>
      <div className="card-big">{withCode(sentence(`${n} ${kind}agents ${first.cause}`))}</div>
      <p className="card-sub">{andList(group.map((p) => p.role))} each stopped the same way. One answer goes to {all}.</p>
      {note && <p className="card-note" role="alert">{note}</p>}
      {done && <CheckRow state="done">Sent “{done}” to {all}</CheckRow>}
      {repliedAt && <p className="reply-sent" role="status">✓ Sent your reply to {all} at {repliedAt}.</p>}
      {replying ? (
        <ReplyField reply team={team} role={first.role} send={sendAll} label={<>Sends your reply to {all} as if typed in their terminals.</>}
          onCancel={() => setReplying(false)} onSent={(at) => { setReplying(false); setRepliedAt(at); onChanged(); }} />
      ) : (
        <div className="card-buttons">
          {shared && !done && <AnswerKeys answers={[shared.label]} disabled={busy} onAnswer={() => void press()} />}
          <TextAction className="reply" onClick={() => setReplying(true)}>Write one reply to {all}</TextAction>
          <span className="grow" />
          <NotAProblem team={team} panes={group} onChanged={onChanged} onNote={setNote} />
        </div>
      )}
    </div>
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
  const resets = l.resets_at ? ` · resets at ${hhmm(new Date(l.resets_at * 1000))}` : "";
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
      setNote(message(e));
      setState("idle");
    }
  };
  const keep = () => {
    localStorage.setItem(KEEP(kind, l), "1");
    setKept(true);
  };
  return (
    <div className="panel-card usage" data-testid="usage" data-card>
      <div className="card-who usage"><span>{name} plan at {Math.round(l.used)}%{resets}</span></div>
      <div className="card-big">{n === 1 ? `${on[0].role} may stop mid-change.` : `${n} agents on the ${name} plan may stop mid-change.`}</div>
      <p className="card-sub">{andList(on.map((p) => p.role))} {n === 1 ? "uses" : "use"} it.{rate}</p>
      {note && <p className="card-note" role="alert">{note}</p>}
      {state === "busy" && <CheckRow state="running">Moving the remaining work to Claude Code…</CheckRow>}
      {state === "done" && <CheckRow state="done">Moved to Claude Code. Each carries on in its own copy</CheckRow>}
      {state === "idle" && (
        <div className="card-buttons">
          {kind !== "claude" && <Key kind="primary" onClick={() => void move()}>Move remaining work to Claude Code</Key>}
          <TextAction onClick={keep}>Keep going on {name}</TextAction>
        </div>
      )}
    </div>
  );
}
