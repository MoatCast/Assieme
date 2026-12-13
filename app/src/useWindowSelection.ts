// Which row the window shows: the one the person picked, the one a link names, or the team's own first choice; and the
// review open over it.
import { useEffect, useRef, useState } from "react";
import type { MergeResult, ReviewWaiting } from "./bridge";
import type { Selection } from "./AgentList";
import { isGroup, type ListModel, type Row } from "./listModel";

/** A link from outside (menu bar, notification): select that agent, or open its review. */
export type OpenLink = { team: string; role: string | null; view: "review" | null; nonce: number };

export const rows = (m: ListModel): Row[] => [...m.needs, ...[...m.working, ...m.done].flatMap((x) => (isGroup(x) ? x.rows : [x]))];

/** The Needs-you row that has waited longest, else Team overview. */
export function initialSelection(model: ListModel): Selection {
  const first = model.needs[0]; // listModel orders Needs you by wait
  return first ? { kind: "agent", role: first.role } : { kind: "view", view: "overview" };
}

export function useWindowSelection({ model, team, open, waiting, undone, refresh }: {
  model: ListModel | null; team: string | null; open: OpenLink | null; waiting: ReviewWaiting[];
  /** A merge was undone (bug 59): its agent's change is back to review. */
  undone?: { role: string; nonce: number } | null; refresh: () => void;
}) {
  const [chosen, setChosen] = useState<{ team: string; sel: Selection } | null>(null);
  const [reviewing, setReviewing] = useState<{ team: string; role: string; ahead: number } | null>(null);
  const [merged, setMerged] = useState<{ role: string; text: string; next?: string } | null>(null);
  const applied = useRef<number | null>(null); // the link from outside already acted on
  const sel = chosen && chosen.team === team ? chosen.sel : null;

  const select = (s: Selection) => {
    if (!team) return;
    setChosen({ team, sel: s });
    setReviewing(null);
    setMerged(null);
  };
  // Review opens in the panel; Back returns to the agent (spec "The panel").
  const review = (t: string, role: string) =>
    setReviewing({ team: t, role, ahead: waiting.find((x) => x.team === t && x.role === role)?.ahead ?? 0 });
  /** A change merged from the open review: the next change in merge order opens, not the agent that just stopped. */
  const showMerged = (m: MergeResult) => {
    const flat = (model?.order ?? []).flatMap((s) => s.roles);
    const next = flat.includes(m.role) ? flat.filter((r) => r !== m.role)[flat.indexOf(m.role)] : undefined;
    setMerged({ role: m.role, next, text: `Merged into ${m.base} · ${reviewing!.ahead === 1 ? "1 commit" : `${reviewing!.ahead} commits`}` });
    if (next && team) setChosen({ team, sel: { kind: "agent", role: next } });
    setReviewing(null);
  };

  // Another team: no review or merge line carries over (declared before the link, which may open a review).
  useEffect(() => {
    setReviewing(null);
    setMerged(null);
  }, [team]);

  // Undo of a merge: the merged line goes, the agent is shown again and its change is read again at once.
  const seenUndo = useRef(undone?.nonce);
  useEffect(() => {
    if (!undone || undone.nonce === seenUndo.current) return;
    seenUndo.current = undone.nonce;
    setMerged(null);
    setReviewing(null);
    if (team) setChosen({ team, sel: { kind: "agent", role: undone.role } });
    refresh();
  }, [undone, team, refresh]);

  // A link from outside names its team. A review opens for that team at once; an agent is selected once that team's
  // map is in, and never a same-named agent of another team. A link acts once.
  useEffect(() => {
    if (!open || applied.current === open.nonce || !open.role) return;
    const here = !!model && team === open.team && rows(model).some((r) => r.role === open.role);
    if (open.view === "review") {
      applied.current = open.nonce;
      review(open.team, open.role);
      if (here && team) setChosen({ team, sel: { kind: "agent", role: open.role } });
      return;
    }
    if (!model || team !== open.team) return;
    applied.current = open.nonce;
    if (here) {
      setChosen({ team, sel: { kind: "agent", role: open.role } });
      setReviewing(null);
    }
  }, [model, team, open, waiting]); // eslint-disable-line react-hooks/exhaustive-deps

  // A team opens on its own rule; a selected agent that leaves the list hands the panel to Team overview (one that
  // stops stays, with Start again).
  useEffect(() => {
    if (!model || !team) return;
    if (!sel) return setChosen((prev) => (prev && prev.team === team ? prev : { team, sel: initialSelection(model) })); // a link may have chosen
    if (sel.kind === "agent" && !rows(model).some((r) => r.role === sel.role))
      setChosen({ team, sel: { kind: "view", view: "overview" } });
  }, [model, team, sel]);

  return { sel, select, reviewing, review, closeReview: () => setReviewing(null), merged, showMerged };
}
