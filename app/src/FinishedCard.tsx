import { useState, type ReactNode } from "react";
import { reviewerHeadline, type ClaimCheck, type Headline, type MergeResult } from "./bridge";
import type { Step } from "./mergeOrder";
import { HELD } from "./MessageWaiting";
import { Key, Spinner, StatusMark, TextAction } from "./ui";
import "./FinishedCard.css";
import { errorText, plural } from "./format";
import { MergeFailed, useMerge } from "./useMerge";
import { usePoll } from "./usePoll";

/** About two lines of the card's words at its narrowest. */
const TWO_LINES = 150;

/** The agent's words cut at the last sentence end that fits two lines; a first sentence longer than that, at a word. */
export function cut(text: string, max = TWO_LINES): string {
  if (text.length <= max) return text;
  const sentences = text.match(/[^.!?]+[.!?]+["”’)]*\s*/g) ?? [];
  let out = "";
  for (const s of sentences) {
    if ((out + s).trimEnd().length > max) break;
    out += s;
  }
  return out.trimEnd() || `${text.slice(0, max).replace(/\s+\S*$/, "")}…`;
}

/** "Committed 7a43a7a9 · lint passed · 650 of 651 tests passed" (Paper "Done: …finished card headline", 11 Dec). */
export function headlineText(h: Headline): ReactNode {
  const t = h.tests;
  // without counts, only a run that passed or failed is named; any other state stays out of the headline
  const plain: Record<string, string> = { passed: "tests pass", ok: "tests pass", failed: "tests fail", bad: "tests fail" };
  const tests = !t ? null : t.total ? `${t.passed ?? 0} of ${t.total} tests passed` : plain[t.state] ?? null;
  const parts: ReactNode[] = [<>Committed <code>{h.committed}</code></>, h.uncommitted && "changes left out of the commit",
    h.lint && "lint passed", tests].filter(Boolean);
  return parts.map((p, i) => <span key={i}>{i > 0 && " · "}{p}</span>);
}

/** The merge-order queue over the card: where this change stands, and the order with the overlapping changes together. */
function Queue({ role, order, onSelect }: { role: string; order: Step[]; onSelect: (role: string) => void }) {
  const flat = order.flatMap((s) => s.roles);
  const i = flat.indexOf(role);
  const number = (r: string) => flat.indexOf(r) + 1;
  const name = (r: string) => (
    <button key={r} type="button" className={`queue-role${r === role ? " now" : ""}`} aria-current={r === role ? "step" : undefined}
      onClick={() => onSelect(r)}>{number(r)} {r}{r === role && " ‹ now"}</button>
  );
  return (
    <div className="queue">
      <div className="queue-nav">
        <TextAction className="queue-step" disabled={i <= 0} onClick={() => onSelect(flat[i - 1])}>‹ Previous</TextAction>
        <strong>Review {i + 1} of {flat.length} in merge order</strong>
        <TextAction className="queue-step" disabled={i >= flat.length - 1} onClick={() => onSelect(flat[i + 1])}>Next ›</TextAction>
      </div>
      <div className="queue-order">
        <div className="queue-label">Merge order</div>
        <div className="queue-steps">
          {order.map((s) => s.roles.length === 1 ? <div key={s.roles[0]} className="queue-one">{name(s.roles[0])}</div> : (
            <div key={s.roles.join()} className="queue-set">
              <p>
                {s.roles.length === 2 ? "Both change" : `${s.roles.length} changes share`}{" "}
                {s.files.length === 1 ? <code>{s.files[0]}</code> : <><code>{s.files[0]}</code> and {plural(s.files.length - 1, "more file")}</>}:
                take <code>{s.roles[0]}</code> first{s.why && `, ${s.why}`}
              </p>
              <div className="queue-set-roles">{s.roles.map(name)}</div>
            </div>
          ))}
        </div>
        <p className="queue-foot">A suggestion from shared files only: changes to different files can still clash in meaning, and the merge check says so.</p>
      </div>
    </div>
  );
}

/** Paper "Done: finish order, merge order, review queue, finished card headline (11 Dec)": the evidence note's headline
 *  first, then the agent's words at a fixed two-line height, so the keys never move while the card updates. */
/** The agent's "already failing on main" claim, as Assieme checks it on main (Paper "claim check on the finished card").
 *  shortcut: says "main" whatever the base branch is called; `Headline` has no base yet. */
function ClaimLine({ check }: { check: ClaimCheck }) {
  const tests = check.tests.map((t, i) => <span key={t}>{i ? (i === check.tests.length - 1 ? " and " : ", ") : ""}<code>{t}</code></span>);
  if (check.state === "pending")
    return <p className="finished-claim"><Spinner label={null} />Not checked yet: “already failing on main”. Assieme is running {tests} on main.</p>;
  if (check.state === "matches") return <p className="finished-claim"><StatusMark state="done" />Matches: the test fails on main too.</p>;
  if (check.state === "mismatch") return <p className="finished-claim"><StatusMark state="failed" />Does not match: the test passes on main.</p>;
  return null; // cannot tell: Paper draws no line for it
}

export default function FinishedCard({ team, role, at, ahead, tip, summary, preview, keys, onReview, onFindings, onMerged, queue }: {
  team: string;
  role: string;
  at: string | null;
  ahead: number; // commits to review
  tip?: string; // the commit the headline is read for: a new one reads it again
  summary: string | null; // the agent's last words
  preview: string; // "Preview running at localhost:5173", or ""
  keys: ReactNode; // the preview's keys
  onReview: () => void;
  /** Its own findings are open: "View findings" while it has no change to review. */
  onFindings?: () => void;
  /** A merge from the card, once the claim check has answered. */
  onMerged?: (m: MergeResult) => void;
  queue?: { order: Step[]; onSelect: (role: string) => void };
}) {
  const [headline, setHeadline] = useState<Headline | null | undefined>(ahead ? undefined : null); // undefined while it is read
  const [more, setMore] = useState(false);
  const [note, setNote] = useState("");
  const claim = headline?.claim_check ?? null;
  // shortcut: says "main" whatever the base branch is called; `Headline` has no base yet.
  const m = useMerge({ team, role, base: "main", onMerged: (r) => onMerged?.(r),
    onAsked: (r) => setNote(r.waiting ? HELD : `Sent to ${role}.`), onProblem: (e) => setNote(errorText(e)) });
  const merge = (force: boolean) => {
    if (!headline) return;
    setNote("");
    void m.merge(headline.tip, force);
  };
  usePoll(async (live) => {
    // an older brain has no headline: the card keeps the agent's words alone
    const h = await reviewerHeadline(team, role).catch(() => null);
    if (live()) setHeadline((was) => h ?? (was?.claim_check?.state === "pending" ? was : null)); // one failed read doesn't end the wait
    return h?.claim_check?.state === "pending" ? undefined : false; // read again until the check on main ends
  }, 3000, [team, role, ahead, tip], ahead > 0);

  const words = summary ?? (ahead ? `${plural(ahead, "change")} ${ahead === 1 ? "is" : "are"} ready to review.` : onFindings ? "" : "Its preview is ready.");
  const short = cut(words);
  const big = headline === undefined ? <span className="finished-reading">Reading <code>{role}</code>’s message…</span>
    : headline ? headlineText(headline) : null;
  const less = short !== words && <> <TextAction className="finished-more" onClick={() => setMore(!more)}>{more ? "Less" : "More"}</TextAction></>;
  const inQueue = queue && queue.order.flatMap((s) => s.roles).length > 1 && queue.order.some((s) => s.roles.includes(role));
  return (
    <>
      {inQueue && <Queue role={role} order={queue.order} onSelect={queue.onSelect} />}
      <div className="panel-card finished" data-testid="card" data-card>
        <div className="card-who finished"><span>{[at ? `${role} finished at ${at}` : `${role} finished`, preview].filter(Boolean).join(" · ")}</span></div>
        {big ? (
          <>
            <div className="card-big finished-headline">{big}</div>
            <p className={`finished-words${more ? " open" : ""}`}>
              {summary ? `“${more ? words : short}”` : words}
              {less}
            </p>
          </>
        ) : words && <div className="card-big">{more ? words : short}{less}</div>}
        {claim && <ClaimLine check={claim} />}
        {note && <p className="card-note" role="alert">{note}</p>}
        {m.failed && <MergeFailed failed={m.failed} />}
        <div className="card-buttons">
          {ahead > 0 && <Key kind="primary" onClick={onReview}>Review changes</Key>}
          {!ahead && onFindings && <Key kind="primary" onClick={onFindings}>View findings</Key>}
          {ahead > 0 && claim?.state === "pending" && <Key disabled>Checking on main…</Key>}
          {ahead > 0 && onMerged && claim?.state === "matches" && <Key disabled={m.busy} onClick={() => merge(false)}>Merge into main</Key>}
          {ahead > 0 && onMerged && claim?.state === "mismatch" && (
            <Key disabled={m.busy} onClick={() => merge(true)}>Merge with {plural(Math.max(claim.failing, 1), "failing test")}</Key>
          )}
          {keys}
        </div>
      </div>
      {m.sheet}
    </>
  );
}
