import { useState, type ReactNode } from "react";
import { reviewAsk, reviewerHeadline, type ClaimCheck, type Headline, type MergeResult } from "./bridge";
import type { Step } from "./mergeOrder";
import { HELD } from "./MessageWaiting";
import { CheckRow, Key, QuestionCard, TextAction, type CardTone, withCode } from "./ui";
import "./FinishedCard.css";
import { andList, didNotFinish, errorText, plural } from "./format";
import { ranTogether } from "./ReviewTests";
import { MergeFailed, Refusal, useMerge } from "./useMerge";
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

export type Proof = { state: "done" | "failed" | "note" | "running" | "pending"; text: ReactNode; detail?: string; warn?: boolean };

/** The one line of what was tested; the first that applies wins (Paper "finished card"). Null from an older service unless tests failed. */
export function proof(h: Headline, role: string): Proof | null {
  const t = h.tests, c = h.claim_check;
  // a full commit id stands for a starting branch that is gone: it is never shown as a branch name
  const name = h.base && !/^([0-9a-f]{40}|[0-9a-f]{64})$/i.test(h.base) ? <code>{h.base}</code> : null;
  const main = name ?? "the starting branch";
  const failed = t?.total ? t.total - (t.passed ?? 0) : 0;
  if (didNotFinish(t)) return { state: "pending", text: "Some tests did not finish" };
  // a claim is the agent's words alone: without a failed run no test is known to have failed
  if (t && (t.state === "failed" || (t.state === "passed" && failed > 0))) {
    const fail = failed > 0 ? `${failed} of ${t.total} tests failed` : "Tests fail";
    if (c?.state === "pending") return { state: "running", text: <>{fail}, checking on {main}</> };
    if (c?.state === "matches" && c.covers) return { state: "note", text: <>{fail}, on {main} too</> };
    if (besides(c) && c?.both && failed > 0) return { state: "failed", text: <>{fail}, {c.both} of them on {main} too</> };
    if (c?.state === "mismatch") return { state: "failed", text: c.same ? <>{fail}, but not on {main}</> : <>{fail}, and one that <code>{role}</code> named passes on {main}</> };
    return { state: "failed", text: fail };
  }
  const not = h.unchecked;
  if (!not) return null;
  if (t?.none_ran) return { state: "pending", text: !t.skipped ? "No test ran" : t.skipped === 1 ? "The only test was skipped" : `All ${t.skipped} tests were skipped` };
  if (t?.state !== "passed") return { state: "pending", text: h.not_run ? "The tests did not run" : "No test result yet" };
  if (t.by === "agent") return { state: "pending", text: <>Tested by <code>{role}</code>, not yet by Assieme</> };
  if (t.tested === "conflict") return { state: "note", warn: true, text: <>Conflicts with {main}, so tested without it</> };
  if (t.tested === "earlier") return { state: "note", warn: true, text: <>{name ?? "The starting branch"} changed after the tests ran</> };
  if (not.includes("changes")) return { state: "pending", text: "The changes are too large or could not be read" };
  if (t.tested !== "together" || not.includes("combined") || !name) return { state: "pending", text: "Tested on its own branch only" };
  const n = t.total;
  return { state: "done", text: <>{n === 1 ? "1 test passes" : n ? `${n} tests pass` : "Tests pass"} together with {name}</>,
    detail: not.includes("skipped") ? "· skipped tests not counted" : t.skipped ? `· ${t.skipped} skipped` : undefined };
}

/** What the agent is asked when Assieme's run on main shows that its failing test is its own; the review asks the same.
 *  With others besides the ones that also fail on main, only for those. */
function fixRequest(h: Headline): string {
  const failed = h.tests?.total ? h.tests.total - (h.tests.passed ?? 0) : 0;
  const fail = (failed > 0 ? `${failed} of ${h.tests!.total} tests fail.` : "Tests fail.") + ranTogether(h.tests?.with);
  const others = besides(h.claim_check), tests = h.claim_check?.tests ?? [];
  if (!others) return `${fail} Please fix this and commit.`;
  return `${fail} ${andList(tests.map((t) => `\`${t}\``))} also ${tests.length === 1 ? "fails" : "fail"} on main. Please fix the other ${others === 1 ? "one" : others} and commit.`;
}

/** How many tests failed on the branch besides the ones that fail on main too; 0 when none did or it is not known. */
const besides = (c?: ClaimCheck | null) => (c?.state === "matches" && !c.covers && c.others) || 0;

/** A change this window merged ("Merged at 14:31") or passed over ("Left for later: 2 tests failed"). */
export type Past = { role: string; text: string };
export type ReviewQueue = { order: Step[]; past?: Past[]; onSelect: (role: string) => void;
  /** Next was pressed over a change that still waits: it is left for later. */
  onPass?: (role: string) => void };

/** Every change in the queue: the past ones first, then what still waits. */
const queued = ({ order, past = [] }: ReviewQueue) =>
  [...new Set([...past.map((p) => p.role), ...order.flatMap((s) => s.roles)])];

/** The merge-order queue over the card: where this change stands, and the order with the overlapping changes together. */
function Queue({ role, queue }: { role: string; queue: ReviewQueue }) {
  const { order, past = [], onSelect, onPass } = queue;
  const flat = queued(queue);
  const i = flat.indexOf(role);
  const waits = (r: string) => order.some((s) => s.roles.includes(r)); // a merged one has no review to open
  const before = flat.slice(0, i).reverse().find(waits), after = flat.slice(i + 1).find(waits);
  const name = (r: string) => {
    const text = <>{flat.indexOf(r) + 1} {r}{r === role && <> <span>now reviewing</span></>}</>;
    return waits(r) ? (
      <button key={r} type="button" className={`queue-role${r === role ? " now" : ""}`} aria-current={r === role ? "step" : undefined}
        onClick={() => onSelect(r)}>{text}</button>
    ) : <div key={r} className="queue-role">{text}</div>;
  };
  // a set whose change to take first was left has no true sentence any more: the rest stand alone
  const steps = order.flatMap((s): Step[] => {
    const roles = s.roles.filter((r) => !past.some((p) => p.role === r));
    return roles.length === s.roles.length ? [s] : roles.map((r) => ({ roles: [r], files: [], why: null }));
  });
  return (
    <div className="queue">
      <div className="queue-nav">
        <TextAction className="queue-step" disabled={!before} onClick={() => before && onSelect(before)}>‹ Previous</TextAction>
        <strong>Review {i + 1} of {flat.length} in merge order</strong>
        <TextAction className="queue-step" disabled={!after} onClick={() => { if (!after) return; if (waits(role)) onPass?.(role); onSelect(after); }}>Next ›</TextAction>
      </div>
      <div className="queue-order">
        <div className="queue-label">Merge order</div>
        <div className="queue-steps">
          {past.map((p) => <div key={p.role} className="queue-one">{name(p.role)}{p.role !== role && <p>{p.text}</p>}</div>)}
          {steps.map((s) => s.roles.length === 1 ? <div key={s.roles[0]} className="queue-one">{name(s.roles[0])}</div> : (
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
      </div>
    </div>
  );
}

/** Paper "finished card": the number of changes, one line of what was tested, then the agent's words. */
export default function FinishedCard({ team, role, at, ahead, tip, summary, preview, tone = "neutral", keys, onReview, onFindings, onMerged, queue, tested, stopped }: {
  team: string;
  role: string;
  at: string | null;
  ahead: number; // commits to review
  tip?: string; // the commit the headline is read for: a new one reads it again
  summary: string | null; // the agent's last words
  preview: string; // "Preview running at localhost:5173", "The preview didn’t start", or ""
  tone?: CardTone; // "note" while its preview didn't start
  keys: ReactNode; // the preview's keys
  onReview: () => void;
  /** Its own findings are open: "View findings" while it has no change to review. */
  onFindings?: () => void;
  /** A merge from the card, once the claim check has answered. */
  onMerged?: (m: MergeResult) => void;
  queue?: ReviewQueue;
  stopped?: boolean; // it stopped before it was done, and the steward is settling that
  tested?: string; // Assieme's last test run of the change: a new one reads the headline again
}) {
  const [headline, setHeadline] = useState<Headline | null | undefined>(ahead ? undefined : null); // undefined while it is read
  const [more, setMore] = useState(false);
  const [note, setNote] = useState<{ text: string; bad?: boolean } | null>(null);
  const [asking, setAsking] = useState(false);
  const [askedTip, setAskedTip] = useState(""); // the commit the agent was asked to fix
  const claim = headline?.claim_check ?? null;
  const covered = claim?.state === "matches" && !!claim.covers; // the merge is refused without
  const others = besides(claim);
  const sent = (r: { waiting?: boolean }) => setNote({ text: r.waiting ? HELD : `Sent to ${role}.` });
  const m = useMerge({ team, role, off: !!headline && (headline.uncommitted || !covered), onMerged: (r) => onMerged?.(r),
    onAsked: (r) => sent(r), onProblem: (e) => setNote({ text: errorText(e), bad: true }) });
  const askToFix = async (h: Headline) => {
    setNote(null);
    setAsking(true);
    try {
      sent(await reviewAsk(team, role, fixRequest(h)));
      setAskedTip(h.tip);
    } catch (e) {
      setNote({ text: errorText(e), bad: true });
    } finally {
      setAsking(false);
    }
  };
  usePoll(async (live) => {
    // an older brain has no headline: the card keeps the agent's words alone
    const h = await reviewerHeadline(team, role).catch(() => null);
    if (live()) setHeadline((was) => h ?? (was?.claim_check?.state === "pending" ? was : null)); // one failed read doesn't end the wait
    return h?.claim_check?.state === "pending" ? undefined : false; // read again until the check on main ends
  }, 3000, [team, role, ahead, tip, tested], ahead > 0);

  const words = summary ?? (ahead || onFindings ? "" : "Its preview is ready.");
  const short = cut(words);
  const quote = ahead > 0; // beside a change the words are the agent's own, in quotation marks
  const shown = more ? words : short;
  const said = <>
    {quote && "“"}{withCode(shown)}{quote && "”"}
    {short !== words && <> <TextAction className="finished-more" onClick={() => setMore(!more)}>{more ? "Less" : "More"}</TextAction></>}
  </>;
  const question = ahead ? `${plural(ahead, "change")} to review${headline?.uncommitted ? " · uncommitted edits" : ""}` : words && said;
  const ended = stopped ? "stopped" : "finished";
  const stale = !!tip && !!headline && headline.tip !== tip; // read for another commit: its line says nothing about this one
  const fact = ahead > 0 && headline && !stale ? proof(headline, role) : null;
  const all = queue ? queued(queue) : [];
  return (
    <>
      {queue && all.length > 1 && all.includes(role) && <Queue role={role} queue={queue} />}
      {/* the wrapper keeps the "Tell" field, which a needs or note card right in the panel hides */}
      <div className="finished">
        <QuestionCard testId="card" tone={tone === "neutral" && fact?.warn ? "note" : tone} question={question}
          label={[at ? `\`${role}\` ${ended} at ${at}` : `\`${role}\` ${ended}`, preview].filter(Boolean).join(" · ")}
          actions={<>
            {ahead > 0 && <Key kind="primary" onClick={onReview}>Review changes</Key>}
            {!ahead && onFindings && <Key kind="primary" onClick={onFindings}>View findings</Key>}
            {ahead > 0 && claim?.state === "pending" && <Key disabled>Checking on main…</Key>}
            {/* with uncommitted edits the review says what to do first */}
            {ahead > 0 && onMerged && headline && covered && !headline.uncommitted
              && <Key disabled={m.busy} onClick={() => { setNote(null); void m.merge(headline.tip, false); }}>Merge into main</Key>}
            {ahead > 0 && headline && (claim?.state === "mismatch" || others > 0)
              && <Key disabled={asking || askedTip === headline.tip} onClick={() => void askToFix(headline)}>Ask {role} to fix {others > 1 ? "them" : "it"}</Key>}
            {keys}
          </>}>
          {ahead > 0 && (headline === undefined || stale) && <CheckRow state="running">Reading <code>{role}</code>’s message…</CheckRow>}
          {fact && (
            <button type="button" className="finished-proof" onClick={onReview}>
              <CheckRow state={fact.state} detail={fact.detail} said={fact.state === "pending" ? "Not checked" : undefined}>{fact.text}</CheckRow>
              <span aria-hidden="true">›</span>
            </button>
          )}
          {quote && words && <p className="finished-words">{said}</p>}
          {note && (note.bad ? <div className="card-note" role="alert"><Refusal text={note.text} /></div> : <p className="card-sub" role="status">{note.text}</p>)}
          {m.failed && <MergeFailed failed={m.failed} />}
        </QuestionCard>
      </div>
      {m.sheet}
    </>
  );
}
