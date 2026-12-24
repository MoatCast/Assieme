// The one card on Team overview for what needs the person (Paper "Main window": question, two agents wait, the whole
// team at its limit, two agents that didn't come back). The agent that waits longest has it; "Next" shows the others in
// the same place, and an answer brings the next one at once.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { agentWork, answerUndo, type CutOffAgent, type CutOffTeam, type HeldAnswer, type Pane, type TeamMap } from "./bridge";
import { asked, isAnswered, type Answer } from "./answers";
import { faced, useSettling } from "./FixButtons";
import { clock, dayKey, errorText, sentence } from "./format";
import { missing, type ListModel, type Row } from "./listModel";
import { HeldLine } from "./MessageWaiting";
import { groupOf, NeedsCard, ReturnCard } from "./NeedsCards";
import { Key, Notice, QuestionCard, TextAction } from "./ui";
import { usePoll } from "./usePoll";

/** `gone`: it didn't come back; else its row under Needs you. `held`: its answer waits for the person's unsent text. */
type Stop = { role: string; row: Row; pane?: Pane; gone?: CutOffAgent; held?: boolean };

/** One card speaks for both: agents stopped by one cause, or paused by the team's limit. */
const shares = (a: Pane, b: Pane, panes: Pane[]) =>
  (a.fix?.budget === "*" && b.fix?.budget === "*") || groupOf(panes, a).some((p) => p.role === b.role);

export function useTeamCard({ team, map, model, cut, watchOnly, answers, onAnswer, onMessage, onChanged, onFailed, onOpenFixes }: {
  team: string; map: TeamMap; model: ListModel; cut?: CutOffTeam;
  /** Assieme only watches the team: its agents are answered in their own terminals. */
  watchOnly: boolean;
  /** What the person answered, by team/role, here or elsewhere in the window; null: taken back. */
  answers: Record<string, Answer | null>; onAnswer: (role: string, a: Answer | null) => void;
  onMessage: (role: string) => void; onChanged: () => void;
  /** What went wrong, or "" once an action worked. */
  onFailed: (text: string) => void;
  onOpenFixes: () => void;
}): { card: ReactNode; notice: ReactNode } {
  const [shown, setShown] = useState("");
  const [openedAt] = useState(Date.now);
  const [closed, setClosed] = useState(0); // the answer whose notice has gone
  const [work, setWork] = useState<{ of: string; task: string | null } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef<"next" | "answer" | null>(null); // what the person did that brings another card
  const id = (role: string) => `${team}/${role}`;

  const queue: Stop[] = [];
  if (!model.stale) { // away: how its agents are isn't known, and no answer reaches them
    const away = missing(cut, map.panes);
    for (const row of model.needs) {
      const gone = away.find((a) => a.role === row.role);
      const pane = map.panes.find((p) => p.role === row.role);
      const answered = !gone && !!pane && isAnswered(answers[id(row.role)], pane);
      if ((answered && !pane.waiting) || (!gone && queue.some((q) => !q.gone && q.pane && pane && shares(q.pane, pane, map.panes)))) continue;
      queue.push({ role: row.role, row, pane, gone, held: answered });
    }
  }
  // The card on screen stays while its agent waits, also when another turns out to have waited longer.
  const at = Math.max(0, queue.findIndex((q) => id(q.role) === shown));
  const stop = queue[at] as Stop | undefined;
  const showing = stop ? id(stop.role) : "";
  useEffect(() => {
    setShown(showing);
    if (moved.current && !box.current?.contains(document.activeElement)) {
      const next = moved.current === "next" ? box.current?.querySelector<HTMLElement>(".overview-next") : null;
      const to = next ?? box.current?.querySelector<HTMLElement>("[data-card]");
      if (to && !next) to.tabIndex = -1; // the card itself, so its question is read out
      to?.focus();
    }
    moved.current = null;
  }, [showing]);

  const pane = stop?.pane;
  // "none" too: a question that comes up where there was no card, or as this view opens, gets no key meant for elsewhere.
  const [open, setOpen] = useState(false);
  useEffect(() => setOpen(true), []);
  const settling = useSettling(!stop || !open ? "none" : `${showing}/${stop.gone ? "gone" : stop.held ? "held" : pane ? faced(pane) : ""}`);
  usePoll(async (live) => {
    const w = await agentWork(team, stop!.role);
    if (live()) setWork({ of: showing, task: w.doing ? w.task : null });
  }, 5000, [showing], pane?.state === "asking" && !pane.holds);

  const undo = async (held: HeldAnswer, role: string) => {
    try {
      const r = await answerUndo(held.id);
      onFailed(r.ok ? "" : r.detail);
      if (r.ok) {
        onAnswer(role, null);
      }
    } catch (e) {
      onFailed(errorText(e));
    }
    onChanged();
  };
  // The latest answer, also one given elsewhere in the window while Undo still reaches it.
  const now = Date.now();
  const sent = Object.entries(answers).flatMap(([k, a]) => (a?.label && k === id(a.role) ? [a] : [])).sort((a, b) => b.nonce - a.nonce)[0];
  const notice = sent && sent.nonce !== closed && (sent.nonce >= openedAt || (sent.held && sent.held.until > now)) && (
    <Notice key={sent.nonce} onDone={() => setClosed(sent.nonce)} ms={sent.held ? Math.max(1, sent.held.until - now) : undefined}
      action={sent.held && <TextAction size="sm" onClick={() => void undo(sent.held!, sent.role)}>Undo</TextAction>}>
      Sent to <code>{sent.role}</code> at {sent.held?.at ?? clock(new Date(sent.nonce))}: “{sent.label}”
    </Notice>
  );
  if (!stop) return { card: null, notice };

  const { role, row, gone } = stop;
  const after = queue.length > 1 ? queue[(at + 1) % queue.length] : null;
  const wait = after?.row.right && after.row.right !== "now" ? `, ${after.row.right}` : "";
  const end = after && (
    <button type="button" className="overview-next" onClick={() => { moved.current = "next"; setShown(id(after.role)); }}>Next: <code>{after.role}</code>{wait} ›</button>
  );
  const reply = () => onMessage(role);
  // One card spoke for every agent paused by the team's limit, so its answer counts for each.
  const answered = (label: string | null, held: HeldAnswer | null = null, stays = false) => {
    if (!box.current || document.activeElement === document.body || box.current.contains(document.activeElement)) moved.current = "answer";
    const all = pane?.fix?.budget === "*" ? map.panes.filter((p) => p.fix?.budget === "*") : pane ? [pane] : [];
    for (const p of all) onAnswer(p.role, { role: p.role, label, held, nonce: Date.now(), key: asked(p), stays });
  };
  const own = !stop.held && !watchOnly && pane?.fix; // it has a card that answers it here
  return {
    notice,
    card: (
      <div className="overview-card" ref={box}>
        {gone && cut ? <ReturnCard cut={cut} agent={gone} end={end} onChanged={onChanged} onNote={onFailed} />
          : own ? <NeedsCard team={team} pane={pane} panes={map.panes} doing={work?.of === showing ? work.task : null} place="team" end={end} keys={!settling}
              fixes={map.done.filter((r) => r.agent === role && r.day === dayKey())} onTerminal={reply} onChanged={onChanged} onNote={onFailed} onOpenFixes={onOpenFixes}
              onSent={(label, held) => answered(label, held)} onActed={(b) => answered(null, null, b.kind === "keep")}
              onHinted={(h) => (h.waiting ? reply() : answered(null))} />
          : <QuestionCard testId="card" tone="needs" label={`\`${role}\` needs you`} end={end}
              question={pane?.state === "asking" && pane.fix ? `“${pane.fix.text}”` : sentence(row.line)}
              actions={<Key kind="primary" onClick={reply}>Open {role}</Key>}>{stop.held && <HeldLine />}</QuestionCard>}
      </div>
    ),
  };
}
