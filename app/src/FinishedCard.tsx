import { useState, type ReactNode } from "react";
import { reviewAsk, reviewerHeadline, type ClaimCheck, type Headline, type MergeResult } from "./bridge";
import type { Step } from "./mergeOrder";
import { HELD } from "./MessageWaiting";
import { Key, QuestionCard, Spinner, StatusMark, TextAction, type CardTone, withCode } from "./ui";
import "./FinishedCard.css";
import { andList, errorText, plural } from "./format";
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

/** "2 changes · Lint passed · 1 of 651 tests failed" (Paper "Done: …finished card headline", 11 Dec). */
export function headlineText(h: Headline, ahead: number): ReactNode {
  const t = h.tests;
  const failed = t?.total ? t.total - (t.passed ?? 0) : 0;
  // a run that failed without a failing test it could count is never said to have passed; any other state stays out
  const tests = !t ? null : t.state === "failed" ? (failed > 0 ? `${failed} of ${t.total} tests failed` : "Tests fail")
    : t.state !== "passed" ? null : failed > 0 ? `${failed} of ${t.total} tests failed` : t.total ? `${t.total} of ${t.total} tests passed` : "Tests pass";
  return [plural(ahead, "change"), h.lint && "Lint passed", tests, h.uncommitted && "uncommitted edits"].filter(Boolean).join(" · ");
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

/** The agent's "already failing on main" claim, as Assieme checks it on main (Paper "claim check on the finished card").
 *  shortcut: says "main" whatever the base branch is called; `Headline` has no base yet. */
function ClaimLine({ check }: { check: ClaimCheck }) {
  const tests = check.tests.map((t, i) => <span key={t}>{i ? (i === check.tests.length - 1 ? " and " : ", ") : ""}<code>{t}</code></span>);
  if (check.state === "pending")
    return <p className="finished-claim"><Spinner label={null} /><span><b>Not checked yet:</b> “already failing on main”. Assieme is running {tests} on main.</span></p>;
  const others = besides(check);
  if (others) return <p className="finished-claim"><StatusMark state="note" inLine /><span><span className="note">Partly matches:</span>{" "}
    {check.tests.length === 1 ? "that test fails" : "those tests fail"} on main too, but {plural(others, "other")} failed here.</span></p>;
  if (check.state === "matches") return <p className="finished-claim"><StatusMark state="done" inLine /><span><span className="ok">Matches:</span> the test fails on main too.</span></p>;
  if (check.state === "mismatch") return <p className="finished-claim"><StatusMark state="failed" inLine /><span><span className="bad">Does not match:</span> the test passes on main.</span></p>;
  return null; // cannot tell: Paper draws no line for it
}

/** Paper "Done: finish order, merge order, review queue, finished card headline (11 Dec)": the evidence note's headline
 *  first, then the agent's words at a fixed two-line height, so the keys never move while the card updates. */
export default function FinishedCard({ team, role, at, ahead, tip, summary, preview, tone = "neutral", keys, onReview, onFindings, onMerged, queue }: {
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
  }, 3000, [team, role, ahead, tip], ahead > 0);

  const words = summary ?? (ahead || onFindings ? "" : "Its preview is ready.");
  const short = cut(words);
  const quote = ahead > 0 || headline; // under a headline the words are the agent's own, in quotation marks
  const shown = more ? words : short;
  const said = <>
    {quote && "“"}{withCode(shown)}{quote && "”"}
    {short !== words && <> <TextAction className="finished-more" onClick={() => setMore(!more)}>{more ? "Less" : "More"}</TextAction></>}
  </>;
  const question = headline === undefined ? <span className="finished-reading">Reading <code>{role}</code>’s message…</span>
    : headline ? headlineText(headline, ahead) : ahead ? `${plural(ahead, "change")} to review` : words && said;
  const all = queue ? queued(queue) : [];
  return (
    <>
      {queue && all.length > 1 && all.includes(role) && <Queue role={role} queue={queue} />}
      {/* the wrapper keeps the "Tell" field, which a needs or note card right in the panel hides */}
      <div className="finished">
        <QuestionCard testId="card" tone={tone} question={question}
          label={[at ? `\`${role}\` finished at ${at}` : `\`${role}\` finished`, preview].filter(Boolean).join(" · ")}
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
          {quote && words && <p className={`finished-words${more ? " open" : ""}`}>{said}</p>}
          {claim && <ClaimLine check={claim} />}
          {note && (note.bad ? <div className="card-note" role="alert"><Refusal text={note.text} /></div> : <p className="card-sub" role="status">{note.text}</p>)}
          {m.failed && <MergeFailed failed={m.failed} />}
        </QuestionCard>
      </div>
      {m.sheet}
    </>
  );
}
