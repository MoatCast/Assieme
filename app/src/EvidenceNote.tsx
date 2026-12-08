import { useEffect, useState, type ReactNode } from "react";
import {
  reviewerChoose, reviewerLater, reviewerNote, reviewerSources, reviewerWrong,
  type CheckedClaim, type Cite, type Fact, type Mark, type ReviewerNote, type ReviewerSource,
} from "./bridge";
import { Key, TextAction } from "./ui";

/** How often the panel asks again while the claims are being listed. */
const PENDING_MS = 3000;

const MARKS: Record<Mark, string> = { matches: "✓", mismatch: "!", cannot_tell: "–" };

const SHORT: Record<Exclude<ReviewerNote["state"], "ready">, string> = {
  working: "The agent is still working",
  not_found: "Assieme could not find this agent's steps",
  in_container: "This agent's steps are in its container and are not read",
  moved: "This agent's branch changed after the review opened. Open the review again to see its steps.",
};

const SKIPPED: Record<NonNullable<ReviewerNote["reason"]>, string> = {
  cap: "Claims were not checked: the daily limit of 50 was reached",
  plan_limit: "Claims were not checked: your Claude plan is close to its limit",
  failed: "Claims were not checked: the model did not answer",
  invalid: "Claims were not checked: the model's answer could not be read",
};

const TOO_BIG = "Cannot tell: the changes are too large to read";
const UNREADABLE = "Cannot tell: a changed file's name could not be read";

/** Repo paths in the code face, then "and N more". */
function files(f: Fact): ReactNode {
  const names = f.text.files.map((p, i) => <span key={p}>{i > 0 && ", "}<code>{p}</code></span>);
  return <>{names}{f.more > 0 && ` and ${f.more} more`}</>;
}

/** The copy for a fact's `state` key (facts.rs). */
function factText(f: Fact): ReactNode {
  const copy: Record<string, ReactNode> = f.kind === "tests" ? {
    passed: "Tests ran after its last edit and passed",
    failed: "Tests ran after its last edit and failed",
    none_ran: "No test command Assieme recognises ran after its last edit",
    project_command: "Cannot tell whether tests passed after its last edit",
    unclean_run: "Cannot tell whether tests passed after its last edit",
  } : f.kind === "outside_edits" ? {
    all_from_edits: "Every changed file came from its edit calls",
    outside: <>{files(f)} changed outside its edit calls</>,
    too_big: TOO_BIG,
    unreadable_path: UNREADABLE,
  } : {
    none_added: "No skip markers added, no test files deleted",
    added: <>Skip marker added in {files(f)}</>,
    deleted: <>{files(f)} deleted</>,
    too_big: TOO_BIG,
    unreadable_path: UNREADABLE,
  };
  return copy[f.state] ?? "Update Assieme to read this line";
}

type Open = { onShowStep: (row: number) => void; onShowDiff: (file: string, line: number) => void };

function StepLink({ cite, label, onShowStep }: { cite: { row: number | null; step?: number; at?: string | null }; label: string; onShowStep: Open["onShowStep"] }) {
  return <><button type="button" className="evidence-link" onClick={() => onShowStep(cite.row!)}>{label} {cite.step}</button>{cite.at && ` · ${cite.at}`}</>;
}

/** Where a fact comes from: "Step N · HH:MM", a file and line of the diff, or a file no step names. */
function CiteText({ fact, cite, named, open }: { fact: Fact; cite: Cite; named: boolean; open: Open }) {
  const file = named && cite.file ? <><code>{cite.file}</code>: </> : null;
  if (cite.row !== null && cite.step) return <span>{file}<StepLink cite={cite} label="Step" onShowStep={open.onShowStep} /></span>;
  if (fact.kind === "outside_edits") return <span>{file}{file ? "not in its steps" : "Not in its steps"}</span>;
  if (!cite.file) return null;
  return (
    <button type="button" className="evidence-link" onClick={() => open.onShowDiff(cite.file!, cite.line ?? 0)}>
      <code>{cite.file}</code>{cite.line ? `, line ${cite.line}` : ""}
    </button>
  );
}

function Wrong({ marked, onMark }: { marked: boolean; onMark: () => void }) {
  return (
    <button type="button" className={`evidence-wrong${marked ? " marked" : ""}`} aria-disabled={marked} onClick={() => !marked && onMark()}>
      {marked ? "Marked wrong" : "Wrong"}
    </button>
  );
}

function Line({ mark, text, cite, marked, onMark }: { mark: Mark; text: ReactNode; cite: ReactNode; marked: boolean; onMark: () => void }) {
  return (
    <div className={`evidence-line evidence-${mark}`}>
      <span className="evidence-mark" aria-label={{ matches: "Matches", mismatch: "Does not match", cannot_tell: "Cannot tell" }[mark]}>{MARKS[mark]}</span>
      <div className="evidence-body">
        <div className="evidence-text">{text}</div>
        <div className="evidence-foot">
          <span className="evidence-cite">{cite}</span>
          <Wrong marked={marked} onMark={onMark} />
        </div>
      </div>
    </div>
  );
}

function claimCite(c: CheckedClaim, onShowStep: Open["onShowStep"]): ReactNode {
  if (c.mark === "cannot_tell") return "No step shows this";
  const verb = c.mark === "matches" ? "Matches" : "Does not match";
  return c.row !== null && c.step ? <>{verb} <StepLink cite={c} label="step" onShowStep={onShowStep} /></> : `${verb} the changes`;
}

/** The port names `Source::name` gives (sources.rs). */
const SERVERS: Record<string, string> = { "1234": "LM Studio", "11434": "Ollama", "8080": "llama.cpp", "1337": "Jan" };
function sourceText(s: ReviewerSource): [string, string] {
  if (s.kind === "claude") return ["Your Claude plan", "One call per review opened, up to 50 a day"];
  if (s.kind === "paired") return ["Your paired computer", `${s.model} · no cost`];
  const port = s.base.replace(/\/$/, "").split(":").pop() ?? "";
  return [`${SERVERS[port] ?? "The model server"} on this Mac`, `${s.model} · no cost`];
}

/** Paper "evidence note, claim check not chosen yet": the one-time choice of who lists the claims. */
function Choice({ onChoose, onNotNow }: { onChoose: (s: ReviewerSource) => Promise<void>; onNotNow: () => Promise<void> }) {
  const [sources, setSources] = useState<ReviewerSource[] | null>(null);
  const [picked, setPicked] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    let stopped = false;
    reviewerSources().then((r) => !stopped && setSources(r.sources), () => !stopped && setSources([]));
    return () => { stopped = true; };
  }, []);
  const run = (fn: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    fn().catch((e: unknown) => setProblem(e instanceof Error ? e.message : String(e))).finally(() => setBusy(false));
  };
  return (
    <div className="evidence-choice">
      <div className="evidence-choice-head">
        <strong>Check what agents say against what they did?</strong>
        <p>A model lists each claim in the agent's last message. Assieme checks every claim against its steps. It never judges the work.</p>
      </div>
      {sources && sources.length === 0 && <p className="evidence-quiet">Assieme found no model server on this Mac, paired computer or Claude plan.</p>}
      {sources && sources.length > 0 && (
        <div className="evidence-sources" role="radiogroup" aria-label="Who lists the claims">
          {sources.map((s, i) => {
            const [name, cost] = sourceText(s);
            return (
              <button key={`${s.kind}${"base" in s ? s.base : ""}${"model" in s ? s.model : ""}`} type="button" role="radio"
                aria-checked={i === picked} className={`evidence-source${i === picked ? " on" : ""}`} onClick={() => setPicked(i)}>
                <i className="evidence-radio" aria-hidden="true" />
                <span><span className="evidence-source-name">{name}</span><span className="evidence-source-cost">{cost}</span></span>
              </button>
            );
          })}
        </div>
      )}
      {problem && <p className="evidence-problem" role="alert">{problem}</p>}
      <div className="evidence-choice-actions">
        <Key kind="primary" size="sm" disabled={busy || !sources?.length} onClick={() => run(() => onChoose(sources![picked]))}>Check claims</Key>
        <TextAction disabled={busy} onClick={() => run(onNotNow)}>Not now</TextAction>
      </div>
    </div>
  );
}

/** The brain's evidence note, from Paper "Main window: review with an evidence note (row D, 7 Dec)": what the agent
 *  did, from its steps, and what it said, each claim checked. Every line cites its step and has a Wrong link. */
export function EvidenceNote({ team, role, tip, onShowStep, onShowDiff }: {
  team: string;
  role: string;
  tip: string;
  onShowStep: (row: number) => void;
  onShowDiff: (file: string, line: number) => void;
}) {
  const [note, setNote] = useState<ReviewerNote | null>(null);
  const [asked, setAsked] = useState(0); // a new value fetches the note again
  const [reopened, setReopened] = useState(false);
  const [marked, setMarked] = useState<Set<string>>(new Set());

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      try {
        const n = await reviewerNote(team, role, tip);
        if (stopped) return;
        setNote(n ?? null);
        if (n?.claims_state === "pending") timer = setTimeout(() => void poll(), PENDING_MS);
      } catch {
        if (!stopped) setNote(null); // an older brain, or a failed read: the review works without the note
      }
    };
    void poll();
    return () => { stopped = true; clearTimeout(timer); };
  }, [team, role, tip, asked]);

  if (!note) return null;
  const open = { onShowStep, onShowDiff };
  const wrong = (key: string, line: Fact["kind"] | CheckedClaim["claim"]["kind"], mark: Mark, row: number | null) => () => {
    setMarked((m) => new Set(m).add(key));
    reviewerWrong(team, role, tip, line, mark, row).catch(() =>
      setMarked((m) => { const n = new Set(m); n.delete(key); return n; }));
  };
  const heading = (verb: "did" | "said", right: ReactNode) => (
    <div className="evidence-head">
      <span className={`evidence-heading ${verb}`}>What <code>{role}</code> {verb}</span>
      <span className="evidence-right">{right}</span>
    </div>
  );

  if (note.state !== "ready")
    return (
      <section className="evidence" aria-label="Evidence note">
        {heading("did", "from its steps")}
        <p className="evidence-quiet">{SHORT[note.state]}</p>
      </section>
    );

  const choosing = note.claims_state === "choose" || reopened;
  const said = (): ReactNode => {
    if (note.claims_state === "pending") return <p className="evidence-quiet">Listing the claims in its last message</p>;
    if (note.claims_state === "skipped") return <p className="evidence-quiet">{note.reason ? SKIPPED[note.reason] : SKIPPED.failed}</p>;
    if (!note.claims?.length) return <p className="evidence-quiet">Its last message has no claims Assieme can check</p>;
    return note.claims.map((c, i) => (
      <Line key={`c${i}`} mark={c.mark} text={`“${c.sentence_text}”`} cite={claimCite(c, onShowStep)}
        marked={marked.has(`c${i}`)} onMark={wrong(`c${i}`, c.claim.kind, c.mark, c.row)} />
    ));
  };

  return (
    <section className="evidence" aria-label="Evidence note">
      {heading("did", note.session?.started ? `from the ${note.session.started} session` : "from its steps")}
      {note.facts.map((f, i) => (
        <div key={f.kind} className="evidence-fact">
          <Line mark={f.mark} text={factText(f)}
            cite={f.cites.length === 0
              ? (f.kind === "skip_markers" && f.mark === "matches" ? "In the test files of the changes" : null)
              : f.cites.map((c, j) => <span key={j}>{j > 0 && ", "}<CiteText fact={f} cite={c} named={f.cites.length > 1} open={open} /></span>)}
            marked={marked.has(`f${i}`)} onMark={wrong(`f${i}`, f.kind, f.mark, f.cites[0]?.row ?? null)} />
        </div>
      ))}
      {choosing ? (
        <Choice
          onChoose={async (s) => { await reviewerChoose(s); setReopened(false); setAsked((n) => n + 1); }}
          // reopened from "listed by": Not now keeps the source already chosen
          onNotNow={async () => { if (!reopened) await reviewerLater(); setReopened(false); setAsked((n) => n + 1); }} />
      ) : note.claims_state !== "off" && (
        <>
          {heading("said", note.source && <>listed by <button type="button" className="evidence-link" onClick={() => setReopened(true)}>{note.source}</button></>)}
          {said()}
        </>
      )}
    </section>
  );
}
