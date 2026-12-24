import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  reviewRunTests, reviewerChoose, reviewerLater, reviewerNote, reviewerSources, reviewerWrong,
  type CheckedClaim, type Cite, type Fact, type Mark, type ReviewerNote, type ReviewerSource,
} from "./bridge";
import { Key, StatusMark, TextAction, type Mark as MarkState } from "./ui";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

/** How often the panel asks again while the claims are being listed or the agent is still working. */
const PENDING_MS = 3000;

/** Paper StatusMark for each mark: a claim it could not check is the dashed ring of a check not made. */
const MARKS: Record<Mark, MarkState> = { matches: "done", mismatch: "note", cannot_tell: "pending" };

const SHORT: Record<Exclude<ReviewerNote["state"], "ready">, string> = {
  working: "The agent is still working",
  not_found: "Assieme could not find this agent's steps",
  in_container: "This agent's steps are in its container and are not read",
  moved: "This agent's branch changed after the review opened. Open the review again to see its steps.",
};

/** The service there says "this Mac" of its own machine. */
const onMachine = (text: string, machine: string | undefined) => (machine ? text.replace("this Mac", machine) : text);

/** Paper "Evidence note: states (row D, 8 Dec)": a skip says nothing about the agent, so it has no mark. `source` is
 *  `Source::name`: "your paired computer" or "LM Studio on this Mac". */
const skipped = (reason: ReviewerNote["reason"], cap: number, source: string | null) => ({
  cap: `Not checked: the ${cap} checks for today are used. Checking starts again tomorrow.`,
  plan_limit: "Not checked: your Claude plan is close to its limit. Open the review again in an hour to check.",
  failed: "Not checked: the model did not answer.",
  unreachable: source === "your paired computer"
    ? "Not checked: the model server on your paired computer is not answering. Start it, then try again."
    : `Not checked: ${source ?? "the model server"} is not answering. Start it, then try again.`,
  invalid: "Not checked: the model's answer could not be read.",
})[reason ?? "failed"];

/** The part of its sentence a claim checks, named before its mark: one sentence can hold two claims. */
const PART: Record<CheckedClaim["claim"]["kind"], string> = {
  tests_pass: "Tests pass", tests_added: "Tests added", builds: "Builds", committed: "Committed",
  file_changed: "File changed", removed: "File removed", lint_passes: "Lint passes", working_tree_clean: "Working tree clean",
};

/** A note from git alone: why its steps and claims are missing (note.rs `git_only`). */
const MISSING = (m: NonNullable<ReviewerNote["missing"]>) => `Its steps and claims are missing: ${{
  no_log: m.since ? `no session log was written in its copy after ${m.since}` : "no session log was written in its copy",
  no_edits: "Assieme could not read its session log",
  copy_gone: "its copy moved or was removed",
}[m.why]}.`;

const TOO_BIG = "Cannot tell: the changes are too large to read";
const UNREADABLE = "Cannot tell: a changed file's name could not be read";

/** Repo paths in the code face, then "and N more". */
function files(f: Fact): ReactNode {
  const names = f.text.files.map((p, i) => <span key={p}>{i > 0 && ", "}<code>{p}</code></span>);
  return <>{names}{f.more > 0 && ` and ${f.more} more`}</>;
}

const CANNOT = "Cannot tell whether tests passed after its last edit";

/** ", 708 of 708" after a run whose summary was read: passed of total, or failed of total. */
const counted = (f: Fact, n: number | undefined) => (n !== undefined && f.total ? `, ${n} of ${f.total}` : "");

/** The copy for a fact's `state` key (facts.rs). */
function factText(f: Fact): ReactNode {
  const copy: Record<string, ReactNode> = f.kind === "tests" ? {
    passed: `Tests ran after its last edit and passed${counted(f, f.passed)}`,
    failed: `Tests ran after its last edit and failed${counted(f, f.total !== undefined && f.passed !== undefined ? f.total - f.passed : undefined)}`,
    none_ran: "No test command Assieme recognises ran after its last edit",
    project_command: CANNOT,
    unclean_run: CANNOT,
    unread_file: `${CANNOT}: the run went to a file it never read`,
    no_summary: `${CANNOT}: the file it read has no summary of the run`,
    piped: <>{CANNOT}: the output was cut by <code>| {f.text.files[0]}</code></>,
    background: `${CANNOT}: the run was still going in the background`,
  } : f.kind === "working_tree" ? {
    clean: "Its copy has no changes left out of the commit",
    uncommitted: "Its copy has changes left out of the commit",
    unknown: "Cannot tell whether its copy has changes left out of the commit",
  } : f.kind === "shared_files" ? {
    shared: <>Shares {files(f)} with <code>{f.with}</code>’s change</>,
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

type ShowStep = (row: number, step: number, at: string | null) => void;
type Open = { onShowStep: ShowStep; onShowDiff: (file: string, line: number) => void };

function StepLink({ cite, label, onShowStep }: { cite: { row: number | null; step?: number; at?: string | null }; label: string; onShowStep: Open["onShowStep"] }) {
  return <><button type="button" className="evidence-link" onClick={() => onShowStep(cite.row!, cite.step!, cite.at ?? null)}>{label} {cite.step}</button>{cite.at && ` · ${cite.at}`}</>;
}

/** Where a fact comes from: "Step N · HH:MM", a file and line of the diff, or a file no step names. */
function CiteText({ fact, cite, named, open }: { fact: Fact; cite: Cite; named: boolean; open: Open }) {
  const file = named && cite.file ? <><code>{cite.file}</code>: </> : null;
  // a run written to a file is judged from the agent's later read of it
  const read = fact.kind === "tests" && (fact.state === "passed" || fact.state === "failed") && fact.text.files[0];
  if (read && cite.row !== null && cite.step)
    return <span>Read from <code>{read}</code> at <StepLink cite={cite} label="step" onShowStep={open.onShowStep} /></span>;
  if (cite.row !== null && cite.step)
    return <span>{file}<StepLink cite={cite} label="Step" onShowStep={open.onShowStep} />{cite.command && <> · <code>{cite.command}</code></>}</span>;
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
      {marked ? "Marked wrong" : "Mark as wrong"}
    </button>
  );
}

function Line({ mark, text, cite, cited, marked, onMark, after }: {
  mark: Mark;
  text: ReactNode;
  cite: ReactNode;
  after?: ReactNode; // a follow-up under the citation: "Run the tests now"
  cited: boolean; // its step is the one open in the main pane
  marked: boolean;
  onMark: () => void;
}) {
  return (
    <div className={`evidence-line evidence-${mark}${cited ? " cited" : ""}`}>
      <span className="evidence-mark" aria-label={{ matches: "Matches", mismatch: "Does not match", cannot_tell: "Cannot tell" }[mark]}><StatusMark state={MARKS[mark]} /></span>
      <div className="evidence-body">
        <div className="evidence-text">{text}</div>
        <div className="evidence-foot">
          <span className="evidence-cite">{cite}</span>
          <Wrong marked={marked} onMark={onMark} />
        </div>
        {after}
      </div>
    </div>
  );
}

function claimCite(c: CheckedClaim, onShowStep: Open["onShowStep"]): ReactNode {
  const part = `${PART[c.claim.kind] ?? "Claim"} · `;
  if (c.mark === "cannot_tell") return `${part}No step shows this`;
  const verb = c.mark === "matches" ? "Matches" : "Does not match";
  return c.row !== null && c.step ? <>{part}{verb} <StepLink cite={c} label="step" onShowStep={onShowStep} /></> : `${part}${verb} the changes`;
}

/** The port names `Source::name` gives (sources.rs). */
const SERVERS: Record<string, string> = { "1234": "LM Studio", "11434": "Ollama", "8080": "llama.cpp", "1337": "Jan" };
export function sourceText(s: ReviewerSource, cap: number): [string, string] {
  if (s.kind === "claude") return ["Your Claude plan", `One call per review opened, up to ${cap} a day`];
  if (s.kind === "paired") return ["Your paired computer", `${s.model} · no cost`];
  const port = s.base.replace(/\/$/, "").split(":").pop() ?? "";
  return [`${SERVERS[port] ?? "The model server"} on this Mac`, `${s.model} · no cost`];
}

/** Paper "evidence note, claim check not chosen yet": the one-time choice of who lists the claims. */
function Choice({ team, machine, cap, current, onChoose, onNotNow }: {
  team: string;
  machine?: string; // the team's, when it isn't this Mac
  cap: number;
  current: string | null; // the source in use, as `Source::name` gives it
  onChoose: (s: ReviewerSource) => Promise<void>;
  onNotNow: () => Promise<void>;
}) {
  const [sources, setSources] = useState<ReviewerSource[] | null>(null);
  const [picked, setPicked] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    let stopped = false;
    reviewerSources(team).then((r) => {
      if (stopped) return;
      setSources(r.sources);
      const inUse = r.sources.findIndex((s) => sourceText(s, cap)[0].toLowerCase() === current?.toLowerCase());
      if (inUse >= 0) setPicked(inUse);
    }, () => !stopped && setSources([]));
    return () => { stopped = true; };
  }, []); // read once, when the choice opens
  const run = (fn: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    fn().catch((e: unknown) => setProblem(errorText(e))).finally(() => setBusy(false));
  };
  return (
    <div className="evidence-choice">
      <div className="evidence-choice-head">
        <strong>Check what agents say against what they did?</strong>
        <p>A model lists each claim in the agent's last message. Assieme checks every claim against its steps. It never judges the work.</p>
      </div>
      {sources && sources.length === 0 && <p className="evidence-quiet">{onMachine("Assieme found no model server on this Mac, paired computer or Claude plan.", machine)}</p>}
      {sources && sources.length > 0 && (
        <div className="evidence-sources" role="radiogroup" aria-label="Who lists the claims">
          {sources.map((s, i) => {
            const [name, cost] = sourceText(s, cap);
            return (
              <button key={`${s.kind}${"base" in s ? s.base : ""}${"model" in s ? s.model : ""}`} type="button" role="radio"
                aria-checked={i === picked} className={`evidence-source${i === picked ? " on" : ""}`} onClick={() => setPicked(i)}>
                <i className="evidence-radio" aria-hidden="true" />
                <span><span className="evidence-source-name">{onMachine(name, machine)}</span><span className="evidence-source-cost">{cost}</span></span>
              </button>
            );
          })}
        </div>
      )}
      {problem && <p className="evidence-problem" role="alert">{problem}</p>}
      <div className="evidence-choice-actions">
        <Key size="sm" disabled={busy || !sources?.length} onClick={() => run(() => onChoose(sources![picked]))}>Check claims</Key>
        <TextAction disabled={busy} onClick={() => run(onNotNow)}>Not now</TextAction>
      </div>
    </div>
  );
}

/** The brain's evidence note, from Paper "Main window: review with an evidence note (row D, 7 Dec)": what the agent
 *  did, from its steps, and what it said, each claim checked. Every line cites its step and has a "Mark as wrong" link. */
export function EvidenceNote({ team, role, tip, stepOpen = false, reopened = false, onReopened, onShowStep, onShowDiff, onNote, onTestsStarted }: {
  team: string;
  role: string;
  tip: string;
  stepOpen?: boolean; // a step this note cited shows in the main pane
  reopened?: boolean; // the person opened the choice of who checks claims again
  onReopened?: (on: boolean) => void;
  onShowStep: ShowStep;
  onShowDiff: (file: string, line: number) => void;
  onNote?: (note: ReviewerNote | null) => void; // the Review's Tests line reads the agent's last run from it
  onTestsStarted?: () => void; // "Run the tests now" started Assieme's run
}) {
  const [note, setNote] = useState<ReviewerNote | null>(null);
  const [asked, setAsked] = useState(0); // a new value fetches the note again
  const [marked, setMarked] = useState<Set<string>>(new Set());
  const [opened, setOpened] = useState(""); // the line whose citation opened the step
  const [running, setRunning] = useState(false);
  const [runProblem, setRunProblem] = useState("");
  const told = useRef(onNote);
  told.current = onNote;
  useEffect(() => told.current?.(note), [note]);

  // the first read after opening asks again when the last check failed: a failure is not kept for the commit
  const retry = useRef(true);
  useEffect(() => { retry.current = true; }, [team, role, tip, asked]);
  usePoll(async (live) => {
    try {
      const n = await reviewerNote(team, role, tip, retry.current);
      if (!live()) return;
      retry.current = false;
      setNote(n ?? null);
      return n?.claims_state === "pending" || n?.state === "working" ? undefined : false;
    } catch {
      if (live()) setNote(null); // an older brain, or a failed read: the review works without the note
      return false;
    }
  }, PENDING_MS, [team, role, tip, asked]);

  if (!note) return null;
  const show = (key: string): ShowStep => (row, step, at) => { setOpened(key); onShowStep(row, step, at); };
  const cited = (key: string) => stepOpen && opened === key;
  const wrong = (key: string, line: Fact["kind"] | CheckedClaim["claim"]["kind"], mark: Mark, row: number | null) => () => {
    setMarked((m) => new Set(m).add(key));
    reviewerWrong(team, role, tip, line, mark, row).catch(() =>
      setMarked((m) => { const n = new Set(m); n.delete(key); return n; }));
  };
  const heading = (verb: "did" | "said", right: ReactNode) => (
    <div className="evidence-head">
      <span className={`evidence-heading ${verb}`}>What <code>{role}</code> {verb}</span>
      {right && <span className="evidence-right">{right}</span>}
    </div>
  );

  const runNow = (f: Fact) => {
    setRunning(true);
    setRunProblem("");
    reviewRunTests(team, role, f.run!).then(() => onTestsStarted?.(), (e: unknown) =>
      setRunProblem(errorText(e))).finally(() => setRunning(false));
  };
  const factLines = note.facts.map((f, i) => (
    <div key={f.kind + (f.with ?? "")} className="evidence-fact">
      <Line mark={f.mark} text={factText(f)}
        cite={f.cites.length === 0
          ? (f.kind !== "skip_markers" || note.missing ? null : f.mark === "matches" ? "In the test files of the changes" : "Skip markers and deleted tests")
          : f.cites.map((c, j) => <span key={j}>{j > 0 && ", "}
            <CiteText fact={f} cite={c} named={f.cites.length > 1} open={{ onShowStep: show(`f${i}`), onShowDiff }} /></span>)}
        after={f.kind === "tests" && f.mark === "cannot_tell" && f.run && (
          <div className="evidence-after">
            <button type="button" className="evidence-run" disabled={running} onClick={() => runNow(f)}>Run the tests now</button>
            {runProblem && <p className="evidence-problem" role="alert">{runProblem}</p>}
          </div>
        )}
        cited={cited(`f${i}`)}
        marked={marked.has(`f${i}`)} onMark={wrong(`f${i}`, f.kind, f.mark, f.cites[0]?.row ?? null)} />
    </div>
  ));

  // steps not found: what git alone knows, and why the rest is missing (§14)
  if (note.state === "not_found" && note.missing)
    return (
      <section className="evidence" aria-label="Evidence note">
        {heading("did", "from git only")}
        {factLines}
        <p className="evidence-missing">{MISSING(note.missing)}</p>
      </section>
    );
  if (note.state !== "ready")
    return (
      <section className="evidence" aria-label="Evidence note">
        {heading("did", null)}
        <p className="evidence-quiet">{SHORT[note.state]}</p>
      </section>
    );

  const choosing = note.claims_state === "choose" || reopened;
  const said = (): ReactNode => {
    if (note.claims_state === "pending") return <p className="evidence-said-line">Checking what <code>{role}</code> said…</p>;
    if (note.claims_state === "skipped")
      return (
        <p className="evidence-said-line">
          {onMachine(skipped(note.reason, note.cap, note.source), note.machine)}
          {(note.reason === "failed" || note.reason === "unreachable") && (
            <> <TextAction onClick={() => setAsked((n) => n + 1)}>Try again</TextAction></>
          )}
        </p>
      );
    if (!note.claims?.length) return <p className="evidence-said-line">Its last message has no claims Assieme can check</p>;
    return note.claims.map((c, i) => (
      <Line key={`c${i}`} mark={c.mark} text={`“${c.sentence_text}”`} cite={claimCite(c, show(`c${i}`))} cited={cited(`c${i}`)}
        marked={marked.has(`c${i}`)} onMark={wrong(`c${i}`, c.claim.kind, c.mark, c.row)} />
    ));
  };

  return (
    <section className="evidence" aria-label="Evidence note">
      {heading("did", note.session?.started ? `Read: the ${note.session.started} session` : "from its steps")}
      {factLines}
      {choosing ? (
        <Choice team={team} machine={note.machine} cap={note.cap} current={note.source}
          onChoose={async (s) => { await reviewerChoose(team, s); onReopened?.(false); setAsked((n) => n + 1); }}
          onNotNow={async () => {
            if (reopened) return onReopened?.(false); // reopened from the menu: it only closes; Settings turns the checks off
            await reviewerLater(team);
            setAsked((n) => n + 1);
          }} />
      ) : note.claims_state !== "off" && (
        <>
          {heading("said", note.source && <>listed by <button type="button" className="evidence-link" onClick={() => onReopened?.(true)}>{onMachine(note.source, note.machine)}</button></>)}
          {said()}
        </>
      )}
    </section>
  );
}
