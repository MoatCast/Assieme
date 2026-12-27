import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  reviewRunTests, reviewerChoose, reviewerLater, reviewerNote, reviewerSources, reviewerWrong,
  type CheckedClaim, type Fact, type Mark, type ReviewerNote, type ReviewerSource,
} from "./bridge";
import { CheckRow, Key, Radio, StatusMark, TextAction } from "./ui";
import { errorText } from "./format";
import { usePoll } from "./usePoll";

/** How often the panel asks again while the claims are being listed or the agent is still working. */
const PENDING_MS = 3000;

const SHORT: Record<Exclude<ReviewerNote["state"], "ready">, string> = {
  working: "The agent is still working",
  not_found: "Assieme could not find this agent’s steps",
  in_container: "This agent’s steps are in its container and are not read",
  moved: "This agent’s branch changed after the review opened. Open the review again to see its steps.",
};

/** The service there says "this Mac" of its own machine. */
const onMachine = (text: string, machine: string | undefined) => (machine ? text.replace("this Mac", machine) : text);

/** Paper "Evidence note: states (row D, 8 Dec)": a skip says nothing about the agent, so it has no mark. `source` is
 *  `Source::name`: "your paired computer" or "LM Studio on this Mac". */
const skipped = (reason: ReviewerNote["reason"], cap: number, source: string | null) => ({
  cap: `Claims not checked: the ${cap} checks for today are used. Checking starts again tomorrow.`,
  plan_limit: "Claims not checked: your Claude plan is close to its limit. Open the review again in an hour to check.",
  failed: "Claims not checked: the model did not answer.",
  unreachable: source === "your paired computer"
    ? "Claims not checked: the model server on your paired computer is not answering. Start it, then try again."
    : `Claims not checked: ${source ?? "the model server"} is not answering. Start it, then try again.`,
  invalid: "Claims not checked: the model’s answer could not be read.",
})[reason ?? "failed"];

/** A note from git alone: why its steps and claims are missing (note.rs `git_only`). */
const MISSING = (m: NonNullable<ReviewerNote["missing"]>) => `Its steps and claims are missing: ${{
  no_log: m.since ? `no session log was written in its copy after ${m.since}` : "no session log was written in its copy",
  no_edits: "its session log shows no finished work in its copy",
  copy_gone: "its copy moved or was removed",
}[m.why]}.`;

const TOO_BIG = "the changes are too large or could not be read";
const UNREADABLE = "a file’s name could not be read";

/** Repo paths in the code face, then "and N more". */
function files(f: Fact): ReactNode {
  const names = f.text.files.map((p, i) => <span key={p}>{i > 0 && ", "}<code>{p}</code></span>);
  return <>{names}{f.more > 0 && ` and ${f.more} more`}</>;
}

const CANNOT = "Cannot tell whether tests passed after its last edit";

/** The tests states where a test command ran and its result could not be told. */
const UNREAD = ["same_step", "piped", "background", "unread_file", "no_summary", "unclean_run"];

/** ", 708 of 708" after a run whose summary was read: passed of total, or failed of total. */
const counted = (f: Fact, n: number | undefined) => (n !== undefined && f.total ? `, ${n} of ${f.total}` : "");

/** The copy for a fact's `state` key (facts.rs). */
function factText(f: Fact, role: string): ReactNode {
  const many = f.text.files.length + f.more > 1;
  const copy: Record<string, ReactNode> = f.kind === "tests" ? {
    passed: `Tests passed after its last edit${counted(f, f.passed)}`,
    failed: `Tests failed after its last edit${counted(f, f.total !== undefined && f.passed !== undefined ? f.total - f.passed : undefined)}`,
    none_ran: "No tests ran after its last edit",
    project_command: CANNOT,
    unclean_run: CANNOT,
    no_run: CANNOT,
    no_summary: CANNOT,
    unread_file: `${CANNOT}: the run went to a file it never read`,
    piped: <>{CANNOT}: the output was cut by <code>| {f.text.files[0]}</code></>,
    background: `${CANNOT}: the run was still going in the background`,
    same_step: `${CANNOT}: both were in the same step`,
  } : f.kind === "working_tree" ? {
    clean: "Its copy has no changes left out of the commit",
    uncommitted: "Its copy has changes left out of the commit",
    unknown: "Cannot tell whether its copy has changes left out of the commit",
  } : f.kind === "shared_files" ? {
    shared: <>Shares {files(f)} with <code>{f.with}</code>’s change</>,
  } : f.kind === "outside_edits" ? {
    outside: <>{files(f)} changed, but no step by <code>{role}</code> edited {many ? "them" : "it"}</>,
    too_big: `Cannot tell whether its steps made every change: ${TOO_BIG}`,
    unreadable_path: `Cannot tell whether its steps made every change: ${UNREADABLE}`,
    shell_step: <>Cannot tell whether its steps made every change: a shell step names {files(f)}</>,
  } : {
    none_added: "No new skips or deleted test files",
    added: <>Skip added in {files(f)}</>,
    deleted: <>{files(f)} {many ? "were" : "was"} deleted</>,
    too_big: `Cannot tell whether tests were skipped or deleted: ${TOO_BIG}`,
    unreadable_path: `Cannot tell whether tests were skipped or deleted: ${UNREADABLE}`,
  };
  return copy[f.state] ?? "Update Assieme to read this line";
}

/** One row of the list. `line`, `mark` and `row` are what a Wrong mark names; `open` is its proof in the main pane: a
 *  step (its number; `row` finds it), a file of the diff, or the agent's message (its row). */
export type Evidence = {
  key: string; line: Fact["kind"] | CheckedClaim["claim"]["kind"]; mark: Mark; row: number | null; text: ReactNode; wrong: boolean;
  open?: { step?: number; file?: string; line?: number; message?: number; at?: string | null };
};

function factOpen(f: Fact): Evidence["open"] {
  const c = f.cites[0];
  if (c && c.row !== null && c.step) return { step: c.step, at: c.at };
  const file = c?.file ?? (f.kind === "shared_files" ? f.text.files[0] : undefined);
  return file ? { file, ...(c?.line ? { line: c.line } : {}) } : undefined;
}

/** A claim is listed only when no step shows it, so it always warns. */
const warns = (e: Evidence) => e.mark === "mismatch" || e.key.startsWith("claim");

/** The note as one list: warnings, what it can't tell, what passed, then the rows marked wrong. A claim
 *  that holds is left out, and one no step shows is a warning. */
export function evidenceRows(note: ReviewerNote, role: string): Evidence[] {
  const facts = note.facts.filter((f) => f.kind !== "outside_edits" || f.mark !== "matches").map((f): Evidence => ({
    key: f.kind + (f.with ?? ""), line: f.kind, mark: f.mark, row: f.cites[0]?.row ?? null, text: factText(f, role), wrong: !!f.wrong,
    open: factOpen(f),
  }));
  // a test command ran and the tests line says its result can't be told; any other state keeps the claim
  const unread = note.facts.some((f) => f.kind === "tests" && f.mark === "cannot_tell" && UNREAD.includes(f.state));
  const claims = (note.claims ?? []).map((c, i): Evidence => {
    const step = c.mark === "mismatch" && c.row !== null ? c.step : undefined;
    return {
      key: `claim${i}`, line: c.claim.kind, mark: c.mark, row: c.row, wrong: !!c.wrong,
      text: <>Said “{c.sentence_text}”, but {step ? `step ${step} shows otherwise` : c.mark === "mismatch" ? "the changes show otherwise" : "no step shows it"}</>,
      open: step ? { step, at: c.at } : note.message ? { message: note.message.row, at: note.message.at } : undefined,
    };
  }).filter((c) => c.mark !== "matches" && !(unread && c.line === "tests_pass" && c.mark === "cannot_tell"));
  const order = (e: Evidence) => (e.wrong ? 3 : warns(e) ? 0 : e.mark === "cannot_tell" ? 1 : 2);
  return [...facts, ...claims].sort((a, b) => order(a) - order(b));
}

/** The brain's note on `tip`, asked again while its claims are being listed. `mark` says a row is wrong, or takes that
 *  back; it throws when the brain could not save it. */
export function useNote(team: string, role: string, tip: string | undefined) {
  const about = `${team}/${role}/${tip}`;
  const [got, setGot] = useState<{ about: string; note: ReviewerNote | null }>({ about, note: null });
  const [asked, setAsked] = useState(0); // a new value fetches the note again
  // the first read after opening asks again when the last check failed: a failure is not kept for the commit
  const retry = useRef(true);
  useEffect(() => { retry.current = true; }, [about, asked]);
  usePoll(async (live) => {
    if (!tip) return false;
    try {
      const n = await reviewerNote(team, role, tip, retry.current);
      if (!live()) return;
      retry.current = false;
      setGot({ about, note: n ?? null });
      return n?.claims_state === "pending" || n?.state === "working" ? undefined : false;
    } catch {
      if (live()) setGot({ about, note: null }); // an older brain, or a failed read: the review works without the note
      return false;
    }
  }, PENDING_MS, [about, asked]);
  const mark = async (e: Evidence, undo = false) => {
    await reviewerWrong(team, role, tip!, e.line, e.mark, e.row, undo);
    // as the brain reads it back: a mark names its kind, mark and row
    setGot((was) => (was.about !== about || !was.note ? was : { about, note: {
      ...was.note,
      facts: was.note.facts.map((f) => (f.kind === e.line && f.mark === e.mark && (f.cites[0]?.row ?? null) === e.row ? { ...f, wrong: !undo } : f)),
      claims: was.note.claims?.map((c) => (c.claim.kind === e.line && c.mark === e.mark && c.row === e.row ? { ...c, wrong: !undo } : c)) ?? null,
    } }));
  };
  return { note: got.about === about ? got.note : null, again: () => setAsked((n) => n + 1), mark };
}

const LOOK: Record<Mark, { state: "done" | "note" | "pending"; label: string }> = {
  matches: { state: "done", label: "Passed" }, mismatch: { state: "note", label: "Note" }, cannot_tell: { state: "pending", label: "Cannot tell" },
};
/** "warning", or "check" when it passed: what a row marked wrong was. */
export const called = (e: Evidence) => (e.mark === "matches" ? "check" : "warning");

/** One row, as Paper CheckRow: its mark, one sentence, and › when it opens its proof. `below`: a follow-up under it. */
function Row({ e, on, onOpen, onUndo, below }: { e: Evidence; on: boolean; onOpen: () => void; onUndo: () => void; below?: ReactNode }) {
  const look = e.wrong ? { state: "pending" as const, label: "Marked wrong" } : warns(e) ? LOOK.mismatch : LOOK[e.mark];
  const line = <>
    <span className="mark"><StatusMark state={look.state} label={look.label} /></span>
    <span className="text">{e.text}</span>
    {e.open && <span className="opens" aria-hidden="true">›</span>}
  </>;
  const classes = `ui-check ${look.state}`;
  return (
    <div className={`evidence-row${on ? " on" : ""}${e.wrong ? " wrong" : ""}`}>
      {e.open ? <button type="button" className={classes} aria-current={on || undefined} onClick={onOpen}>{line}</button> : <div className={classes}>{line}</div>}
      {e.wrong ? <div className="evidence-below"><span>You marked this {called(e)} wrong</span><TextAction size="sm" onClick={onUndo}>Undo</TextAction></div> : below}
    </div>
  );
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
function Choice({ team, machine, cap, current, asked, onChoose, onNotNow }: {
  asked: boolean; // the person opened it from the menu, which may be below the fold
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
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => { if (asked) box.current?.scrollIntoView?.({ block: "nearest" }); }, [sources]); // eslint-disable-line react-hooks/exhaustive-deps
  const run = (fn: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    fn().catch((e: unknown) => setProblem(errorText(e))).finally(() => setBusy(false));
  };
  return (
    <div className="evidence-choice" ref={box}>
      <div className="evidence-choice-head">
        <strong>Check what agents say against what they did?</strong>
        <p>A model lists each claim in the agent’s last message. Assieme checks every claim against its steps. It never judges the work.</p>
      </div>
      {sources && sources.length === 0 && <p className="evidence-quiet">{onMachine("Assieme found no model server on this Mac, paired computer or Claude plan.", machine)}</p>}
      {sources && sources.length > 0 && (
        <div className="evidence-sources" role="radiogroup" aria-label="Who lists the claims">
          {sources.map((s, i) => {
            const [name, cost] = sourceText(s, cap);
            return (
              <div key={`${s.kind}${"base" in s ? s.base : ""}${"model" in s ? s.model : ""}`} className={`evidence-source${i === picked ? " on" : ""}`}>
                <Radio name="who-checks-claims" checked={i === picked} onChange={() => setPicked(i)}>
                  <><span className="evidence-source-name">{onMachine(name, machine)}</span> <span className="evidence-source-cost">{cost}</span></>
                </Radio>
              </div>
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

/** The evidence note, from Paper "Evidence note: states" and "Main window: review with an evidence note": what the agent
 *  did, in one list with the warnings first. A row opens its proof beside it. */
export function EvidenceNote({ team, role, note, open, onOpen, onUndo, onAgain, reopened = false, onReopened, onTestsStarted }: {
  team: string;
  role: string;
  note: ReviewerNote;
  open?: string | null; // the key of the row whose proof shows
  onOpen: (e: Evidence) => void;
  onUndo: (e: Evidence) => void;
  onAgain: () => void; // read the note again
  reopened?: boolean; // the person opened the choice of who checks claims again
  onReopened?: (on: boolean) => void;
  onTestsStarted?: () => void; // "Run the tests now" started Assieme's run
}) {
  const [running, setRunning] = useState(false);
  const [runProblem, setRunProblem] = useState("");
  const run = note.facts.find((f) => f.kind === "tests" && f.mark === "cannot_tell")?.run;
  const runNow = () => {
    setRunning(true);
    setRunProblem("");
    reviewRunTests(team, role, run!).then(() => onTestsStarted?.(), (e: unknown) =>
      setRunProblem(errorText(e))).finally(() => setRunning(false));
  };
  const rows = evidenceRows(note, role).map((e) => (
    <Row key={e.key} e={e} on={e.key === open} onOpen={() => onOpen(e)} onUndo={() => onUndo(e)}
      below={e.line === "tests" && run && <>
        <div className="evidence-below"><TextAction size="sm" align="start" disabled={running} onClick={runNow}>Run the tests now</TextAction></div>
        {runProblem && <p className="evidence-problem" role="alert">{runProblem}</p>}
      </>} />
  ));
  const gitOnly = note.state === "not_found" && note.missing;
  const quiet = note.state !== "ready" && !gitOnly;
  const right = gitOnly ? "from git only" : note.session?.started && `Read: the ${note.session.started} session`;
  const choosing = note.state === "ready" && (note.claims_state === "choose" || reopened);
  return (
    <section className="evidence" aria-label="Evidence note">
      <div className="evidence-head">
        <span className="evidence-heading">What <code>{role}</code> did</span>
        {right && <span>{right}</span>}
      </div>
      {quiet ? <p className="evidence-quiet">{SHORT[note.state as keyof typeof SHORT]}</p> : (
        <div className="evidence-list">
          {rows}
          {!choosing && note.claims_state === "pending" && <div className="evidence-checking"><CheckRow state="running">Checking what <code>{role}</code> said…</CheckRow></div>}
          {!choosing && note.claims_state === "skipped" && (
            <p className="evidence-skipped">
              {onMachine(skipped(note.reason, note.cap, note.source), note.machine)}
              {(note.reason === "failed" || note.reason === "unreachable") && <> <TextAction size="sm" onClick={onAgain}>Try again</TextAction></>}
            </p>
          )}
        </div>
      )}
      {gitOnly && <p className="evidence-missing">{MISSING(gitOnly)}</p>}
      {choosing && (
        <Choice asked={reopened} team={team} machine={note.machine} cap={note.cap} current={note.source}
          onChoose={async (s) => { await reviewerChoose(team, s); onReopened?.(false); onAgain(); }}
          onNotNow={async () => {
            if (reopened) return onReopened?.(false); // reopened from the menu: it only closes; Settings turns the checks off
            await reviewerLater(team);
            onAgain();
          }} />
      )}
    </section>
  );
}
