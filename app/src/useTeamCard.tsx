// The one card on Team overview for what needs the person (Paper "Main window": question, two agents wait, the whole
// team at its limit, two agents that didn't come back). The agent that waits longest has it; "Next" shows the others in
// the same place, and an answer brings the next one at once.
import { useEffect, useRef, useState, type ReactNode } from "react";
import { agentWork, answerUndo, type CutOffAgent, type CutOffTeam, type HeldAnswer, type Pane, type TeamMap } from "./bridge";
import { faced, useSettling } from "./FixButtons";
import { clock, dayKey, errorText, sentence } from "./format";
import type { ListModel, Row } from "./listModel";
import { HeldLine } from "./MessageWaiting";
import { groupOf, NeedsCard, ReturnCard } from "./NeedsCards";
import { Key, Notice, QuestionCard, TextAction } from "./ui";
import { usePoll } from "./usePoll";

/** `gone`: it didn't come back; else its row under Needs you. `held`: its answer waits for the person's unsent text. */
type Stop = { role: string; row?: Row; pane?: Pane; gone?: CutOffAgent; held?: boolean };

/** The agents that didn't come back; one whose terminal runs again is newer than the list. */
export const missing = (cut: CutOffTeam | undefined, panes: Pane[]) =>
  (cut?.agents ?? []).filter((a) => !panes.some((p) => p.role === a.role && p.live));

/** One card speaks for both: agents stopped by one cause, or paused by the team's limit. */
const shares = (a: Pane, b: Pane, panes: Pane[]) =>
  (a.fix?.budget === "*" && b.fix?.budget === "*") || groupOf(panes, a).some((p) => p.role === b.role);

export function useTeamCard({ team, map, model, cut, watchOnly, onMessage, onChanged, onFailed, onOpenFixes }: {
  team: string; map: TeamMap; model: ListModel; cut?: CutOffTeam;
  /** Assieme only watches the team: its agents are answered in their own terminals. */
  watchOnly: boolean;
  onMessage: (role: string) => void; onChanged: () => void;
  /** What went wrong, or "" once an action worked. */
  onFailed: (text: string) => void;
  onOpenFixes: () => void;
}): { card: ReactNode; notice: ReactNode } {
  const [given, setGiven] = useState<Record<string, string>>({}); // team/role → the question answered here
  const [shown, setShown] = useState("");
  const [sent, setSent] = useState<{ role: string; label: string; at: string; held: HeldAnswer | null; ms?: number } | null>(null);
  const [work, setWork] = useState<{ of: string; task: string | null } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const moved = useRef(false);
  const id = (role: string) => `${team}/${role}`;

  // An answer is done with once the agent moves on, or when it never arrived: the same question can come again.
  useEffect(() => {
    const over = map.panes.filter((p) => given[id(p.role)] && (p.fix?.id !== given[id(p.role)] || p.fix.failed));
    if (over.length) setGiven((g) => Object.fromEntries(Object.entries(g).filter(([k]) => !over.some((p) => id(p.role) === k))));
  }, [map]); // eslint-disable-line react-hooks/exhaustive-deps

  const queue: Stop[] = [];
  if (!model.stale) { // away: how its agents are isn't known, and no answer reaches them
    for (const gone of missing(cut, map.panes)) queue.push({ role: gone.role, gone });
    for (const row of model.needs) {
      const pane = map.panes.find((p) => p.role === row.role);
      const answered = !!pane?.fix && given[id(row.role)] === pane.fix.id && !pane.fix.failed;
      if ((answered && !pane.waiting) || queue.some((q) => q.role === row.role || (q.pane && pane && shares(q.pane, pane, map.panes)))) continue;
      queue.push({ role: row.role, row, pane, held: answered });
    }
  }
  // The card on screen stays while its agent waits, also when another turns out to have waited longer.
  const at = Math.max(0, queue.findIndex((q) => id(q.role) === shown));
  const stop = queue[at] as Stop | undefined;
  const showing = stop ? id(stop.role) : "";
  useEffect(() => {
    setShown(showing);
    if (moved.current && !box.current?.contains(document.activeElement)) box.current?.querySelector<HTMLElement>(".overview-next")?.focus();
    moved.current = false;
  }, [showing]);

  const pane = stop?.pane;
  // "none" too: a question that comes up where there was no card gets no key meant for elsewhere.
  const settling = useSettling(!stop ? "none" : `${showing}/${stop.gone ? "gone" : stop.held ? "held" : pane ? faced(pane) : ""}`);
  usePoll(async (live) => {
    const w = await agentWork(team, stop!.role);
    if (live()) setWork({ of: showing, task: w.doing ? w.task : null });
  }, 5000, [showing], pane?.state === "asking" && !pane.holds);

  const undo = async (held: HeldAnswer, role: string) => {
    try {
      const r = await answerUndo(held.id);
      onFailed(r.ok ? "" : r.detail);
      if (r.ok) {
        setSent(null);
        setGiven(({ [id(role)]: _, ...rest }) => rest);
      }
    } catch (e) {
      onFailed(errorText(e));
    }
    onChanged();
  };
  const notice = sent && (
    <Notice key={`${sent.role}/${sent.at}/${sent.label}`} onDone={() => setSent(null)} ms={sent.ms}
      action={sent.held && <TextAction size="sm" onClick={() => void undo(sent.held!, sent.role)}>Undo</TextAction>}>
      Sent to <code>{sent.role}</code> at {sent.at}: “{sent.label}”
    </Notice>
  );
  if (!stop) return { card: null, notice };

  const { role, row, gone } = stop;
  const after = queue.length > 1 ? queue[(at + 1) % queue.length] : null;
  const wait = after?.row?.right && after.row.right !== "now" ? `, ${after.row.right}` : "";
  const end = after && (
    <button type="button" className="overview-next" onClick={() => { moved.current = true; setShown(id(after.role)); }}>Next: <code>{after.role}</code>{wait} ›</button>
  );
  const open = () => onMessage(role);
  const answered = () => pane?.fix && setGiven((g) => ({ ...g, [id(role)]: pane.fix!.id }));
  const own = !stop.held && !watchOnly && pane?.fix; // it has a card that answers it here
  return {
    notice,
    card: (
      <div className="overview-card" ref={box}>
        {gone && cut ? <ReturnCard cut={cut} agent={gone} end={end} onChanged={onChanged} onNote={onFailed} />
          : own ? <NeedsCard team={team} pane={pane} panes={map.panes} doing={work?.of === showing ? work.task : null} place="team" end={end} keys={!settling}
              fixes={map.done.filter((r) => r.agent === role && r.day === dayKey())} onTerminal={open} onChanged={onChanged} onNote={onFailed} onOpenFixes={onOpenFixes}
              onSent={(label, held) => {
                answered();
                setSent({ role, label, at: held?.at ?? clock(new Date()), held: held ?? null, ms: held && Math.max(1, held.until - Date.now()) });
              }}
              onHinted={(h) => (h.waiting ? open() : answered())} />
          : <QuestionCard testId="card" tone="needs" label={`\`${role}\` needs you`} end={end}
              question={pane?.state === "asking" && pane.fix ? `“${pane.fix.text}”` : sentence(row!.line)}
              actions={<Key kind="primary" onClick={open}>Open {role}</Key>}>{stop.held && <HeldLine />}</QuestionCard>}
      </div>
    ),
  };
}
