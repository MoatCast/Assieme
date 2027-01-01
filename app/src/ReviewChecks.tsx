import { useEffect, useState, type ReactNode } from "react";
import { reviewerHeadline, reviewRunTests, type Fact, type Headline, type ReviewCheck, type ReviewData, type ReviewerNote } from "./bridge";
import { called, evidenceRows, LOOK, MISSING, NoteState, warns, type Evidence } from "./EvidenceNote";
import { andList, errorText, plural } from "./format";
import { StepBody, useEscape, type OpenStep } from "./ReviewDiff";
import { covered, onMain, TestQuestion } from "./ReviewTests";
import { StatusMark, TextAction, Tooltip, withCode } from "./ui";
import { usePoll } from "./usePoll";

/** Review's left side, from Paper "Review: each fact once": what needs attention, one line each, then one line for what
 *  passed. A line opens its proof beside it. */

type Look = { state: "done" | "failed" | "note" | "checking" | "pending"; label: string };
/** Paper's StatusMark for each check; the label is what a screen reader says before the check's words. */
const MARKS: Record<ReviewCheck["state"], Look> = {
  ok: { state: "done", label: "Passed" }, bad: { state: "failed", label: "Problem" }, warn: { state: "note", label: "Note" },
  running: { state: "checking", label: "Running" }, none: { state: "note", label: "Not checked" },
};
const WRONG: Look = { state: "pending", label: "Marked wrong" };
const NOT_CHECKED: Look = { state: "pending", label: "Note" };
const NOT_RUN: Look = { state: "pending", label: "Not checked" };
const lookOf = (e: Evidence): Look => (e.wrong ? WRONG : warns(e) ? LOOK.mismatch : LOOK[e.mark]);

/** File and branch names inside a check's words are set in the code face, as in Paper. */
export function rich(id: string, text: string): ReactNode {
  const conflicts = id === "conflicts" && text.match(/^(No conflicts with |Conflicts with )(\S+)(?: in (.+))?$/);
  if (conflicts) return <>{conflicts[1]}<code>{conflicts[2]}</code>{conflicts[3] && <> in <code>{conflicts[3]}</code></>}</>;
  const also = text.match(/^(\S+) also changed (.+)$/);
  if (also) return <><code>{also[1]}</code> also changed <code>{also[2]}</code></>;
  const dirty = text.match(/^(\S+)( has uncommitted edits in its copy| is still reading)$/);
  if (dirty) return <><code>{dirty[1]}</code>{dirty[2]}</>;
  return text;
}

const passes = (n: number) => `${plural(n, "test")} ${n === 1 ? "passes" : "pass"}`;
const together = (c: ReviewCheck) => c.with && <> together with <code>{c.with}</code></>;
/** The one line for what passed. */
function passedText(checks: ReviewCheck[]): ReactNode {
  const ok = (id: string) => checks.find((c) => c.id === id && c.state === "ok");
  const [tests, conflicts] = [ok("tests"), ok("conflicts")];
  if (!tests) return conflicts ? "No conflicts" : "Other checks passed";
  // a command can end well after a failed test: the service's words have both counts
  const pass = tests.failed ? tests.text : tests.passed ? passes(tests.passed) : "Tests pass";
  return tests.with ? <>{pass}{together(tests)}</> : conflicts ? `${pass}, no conflicts` : pass;
}

/** A run without a pass or a failure of its own: what Assieme ran is its proof. */
const byAssieme = (c: ReviewCheck) => c.state === "none" && !!(c.command || c.with) && !!(c.none_ran || c.unfinished);

/** The tests as the opened checks say them: who ran what, on which commit. Runs in several folders have no one command:
 *  the service's words name the folders. */
function ranText(c: ReviewCheck, tip: string): ReactNode {
  const at = c.at && ` at ${c.at}`;
  if (byAssieme(c)) return <>{c.text}. Assieme ran {c.command ? <code>{c.command}</code> : "the tests"}{together(c)}{at} on commit <code>{tip.slice(0, 8)}</code></>;
  if (c.state !== "ok" && c.state !== "bad") return c.text;
  const says = !c.command || c.state !== "ok" || !c.passed ? c.text : c.failed ? `${c.passed} of ${c.passed + c.failed} tests pass` : passes(c.passed);
  return <>
    {says}{c.command && c.skipped ? `, ${c.skipped} skipped` : ""}{c.command && <>, run by Assieme with <code>{c.command}</code></>}{at} on
    commit <code>{tip.slice(0, 8)}</code>{c.with && ","}{together(c)}{!c.command && c.skipped ? `, ${c.skipped} skipped in total` : ""}{c.state === "ok" && c.detail && `. ${c.detail}`}
  </>;
}

/** What Assieme did not check, in one line; null when it checked all of it, or an older service does not say. */
function notChecked(h: Headline | null, data: ReviewData): string | null {
  const tests = data.checks.find((c) => c.id === "tests");
  // a full commit id stands for a starting branch that is gone: it is never shown as a branch name
  const base = !h?.base || /^([0-9a-f]{40}|[0-9a-f]{64})$/i.test(h.base) ? "the starting branch" : `\`${h.base}\``;
  const says = {
    // the agent's own command, or a failure in another folder, has its line already
    tests: data.checks.some((c) => c.id === "extra-tests") || tests?.state === "bad" ? "the project’s other tests" : "the tests",
    combined: `the tests together with ${base}’s newest commits`, skipped: "how many tests were skipped", changes: "the changes",
  };
  const not = (h?.unchecked ?? []).filter((u) => !(u === "tests" && tests?.state === "running") && !(u === "combined" && (tests?.with || !data.ahead)) && !(u === "skipped" && tests?.none_ran));
  return not.length ? `Not checked: ${andList(not.map((u) => says[u]))}` : null;
}

/** Where each row of the evidence shows. */
export type Lines = {
  attention: Evidence[];
  /** What passed, then what the person marked wrong: in the opened checks. */
  passed: Evidence[];
  /** The agent's own last run, when it belongs to Assieme's failing run. */
  beside?: Evidence;
  /** The files no step of the agent edited, or that only a shell step names: a note on each file's row, in place of a line. */
  outside?: { e: Evidence; files: string[] };
  /** What could not be checked because the agent's copy is gone: in the line for its missing steps. */
  gone: Evidence[];
};
export function arrange(data: ReviewData, note: ReviewerNote | null): Lines {
  if (!note) return { attention: [], passed: [], gone: [] };
  const all = evidenceRows(note, data.role);
  const fact = note.facts.find((f) => f.kind === "outside_edits" && (f.mark === "mismatch" || f.state === "shell_step"));
  // more files than it names, or one the review does not list: it stays a line
  const named = fact && !fact.more && fact.text.files.every((p) => data.files.some((f) => f.path === p));
  const outside = named ? all.find((e) => e.line === "outside_edits") : undefined;
  const failed = data.checks.some((c) => c.id === "tests" && c.state === "bad");
  const beside = failed ? all.find((e) => e.line === "tests" && lastRun(note)) : undefined;
  const compared = others(data.checks).map((o) => `shared_files${o.with}`); // that line has the comparison
  const dirty = data.checks.some((c) => c.id === "uncommitted"); // that line has the way out
  const gone = all.filter((e) => note.missing?.why === "copy_gone" && e.line === "working_tree" && e.mark === "cannot_tell" && !e.wrong);
  const rows = all.filter((e) => e !== outside && e !== beside && !gone.includes(e) && !compared.includes(e.key) && !(dirty && e.line === "working_tree"));
  return {
    attention: rows.filter((e) => !e.wrong && (e.mark !== "matches" || warns(e))),
    passed: [...rows.filter((e) => !e.wrong && e.mark === "matches"), ...rows.filter((e) => e.wrong)],
    beside, gone, outside: outside && { e: outside, files: fact!.text.files },
  };
}

/** How the agent's own last run ended, or null when none was read. */
const lastRun = (note: ReviewerNote | null): Fact["state"] | null =>
  note?.facts.find((f) => f.kind === "tests" && (f.state === "passed" || f.state === "failed"))?.state ?? null;

/** "builder-2 also changed config.py", one for each other agent. */
const others = (checks: ReviewCheck[]) => checks.filter((c) => c.id === "own-files" && c.state === "warn")
  .flatMap((c) => c.text.split("; ").map((text) => ({ text, with: text.match(/^(\S+) also changed/)?.[1] })));

/** One line: its mark, what it says, and › when it opens its proof. Open, it goes `onBack`. `end`: its action, `below`:
 *  a follow-up under it. */
function Line({ look, on, wrong, onOpen, onBack, end, below, children }: {
  look: Look; on?: boolean; wrong?: boolean; onOpen?: () => void; onBack?: () => void; end?: ReactNode; below?: ReactNode; children: ReactNode;
}) {
  const back = on ? onBack : undefined;
  const inner = <>
    <span className="mark"><StatusMark state={look.state} label={look.label} /></span>
    <span className="text">{children}</span>
    {onOpen && <span className="opens" aria-hidden="true">›</span>}
    {end}
  </>;
  const classes = `ui-check ${look.state}`;
  return (
    <div className={`check-line${on ? " on" : ""}${wrong ? " wrong" : ""}`}>
      {/* always in a Tooltip, empty while closed: drawn anew, the button would lose the keyboard */}
      {onOpen ? <Tooltip text={back ? "Back to the changes" : ""}><button type="button" className={classes} aria-current={on || undefined} onClick={back ?? onOpen}>{inner}</button></Tooltip>
        : <div className={classes}>{inner}</div>}
      {below && <div className="check-below">{below}</div>}
    </div>
  );
}

/** No test command was found: the field for one opens under the line. */
function NoTestCommand({ team, onSet }: { team: string; onSet: () => void }) {
  const [open, setOpen] = useState(false);
  return (
    <Line look={NOT_RUN} end={<TextAction size="sm" align="end" aria-expanded={open} aria-label="Set the test command" onClick={() => setOpen(!open)}>Set it</TextAction>}
      below={open && <TestQuestion team={team} onSet={onSet} />}>Tests have no command</Line>
  );
}

/** Why the agent's steps could not be read, in the few words its line has. */
const WHY = {
  no_log: "it has no session log", no_edits: "its session log shows no finished work", copy_gone: "its copy is gone",
};

/** The agent's own command, run by Assieme: its last run could not be read. */
function RunNow({ data, run, onStarted }: { data: ReviewData; run: NonNullable<Fact["run"]>; onStarted: () => void }) {
  const [running, setRunning] = useState(false);
  const [problem, setProblem] = useState("");
  return <>
    <TextAction size="sm" align="start" disabled={running} onClick={() => {
      setRunning(true);
      setProblem("");
      reviewRunTests(data.team, data.role, run).then(onStarted, (e: unknown) => setProblem(errorText(e))).finally(() => setRunning(false));
    }}>Run the tests now</TextAction>
    {problem && <p className="evidence-problem" role="alert">{problem}</p>}
  </>;
}

/** What `onCheck` and `open` call the line for what passed. */
export const PASSED = "check:passed";
/** And the line for what did not run because the agent's steps are missing. */
export const NOT_RUN_KEY = "check:not-run";
/** The opened checks have a row. */
export const anyPassed = (data: ReviewData, lines: Lines) => data.checks.some((c) => c.state === "ok") || lines.passed.length > 0;

/** What `open` calls a line whose page of the copy shows: a check, or the other agent compared. */
export const pageKey = (of: string) => `page:${of}`;

export function CheckLines({ data, note, lines, open, choosing, readingSaid, follow, opener, compare, onOpen, onCheck, onBack, onAgain, onTestsStarted, onTestsSet }: {
  data: ReviewData;
  note: ReviewerNote | null;
  lines: Lines;
  open: string | null; // the line whose proof shows
  choosing: boolean; // who checks the claims is being chosen
  readingSaid?: boolean; // the footer says that a reviewer is still reading
  follow: (c: ReviewCheck) => ReactNode; // what to do about a check, under its line
  opener: (c: ReviewCheck) => (() => void) | undefined; // a page of the copy that shows it better than its output
  compare: (other: string) => void;
  onOpen: (e: Evidence) => void;
  onCheck: (key: string) => void;
  onBack: () => void; // from an open line to the changes
  onAgain: () => void; // read the note again
  onTestsStarted: () => void;
  onTestsSet: () => void;
}) {
  const run = note?.facts.find((f) => f.kind === "tests" && f.mark === "cannot_tell")?.run;
  const onlyWrong = !data.checks.some((c) => c.state === "ok") && lines.passed.every((e) => e.wrong);
  const line = (c: ReviewCheck) => {
    const key = `check:${c.id}`;
    if (c.id === "tests" && c.ask) return <NoTestCommand key={key} team={data.team} onSet={onTestsSet} />;
    const fails = c.id === "tests" && c.state === "bad";
    const main = fails && onMain(data.claim_check, c.failed ?? 0, data.role, data.base);
    const disagree = fails && !c.with && lines.beside && !lines.beside.wrong && lastRun(note) === "passed";
    return (
      <Line key={key} look={fails && covered(data.claim_check) ? MARKS.warn : MARKS[c.state]} on={open === key || open === pageKey(c.id)} onOpen={opener(c) ?? (fails || c.detail.trim() || (c.id === "tests" && byAssieme(c)) ? () => onCheck(key) : undefined)} onBack={onBack} below={follow(c)}>
        {fails ? <>{c.text}{main || together(c)}{!main && disagree && <>, but <code>{data.role}</code>’s last run passed</>}</> : rich(c.id, c.text)}
      </Line>
    );
  };
  const of = (...states: ReviewCheck["state"][]) => data.checks.filter((c) => states.includes(c.state) && c.id !== "own-files" && !(readingSaid && c.id === "reviewer")).map(line);
  return (
    <div className="check-lines">
      {of("bad")}
      {of("warn", "none")}
      {others(data.checks).map((o) => <Line key={o.text} look={MARKS.warn} on={!!o.with && open === pageKey(o.with)} onOpen={o.with ? () => compare(o.with!) : undefined} onBack={onBack}>{rich("own-files", o.text)}</Line>)}
      {lines.attention.map((e) => (
        <Line key={e.key} look={lookOf(e)} on={open === e.key} onOpen={e.open && (() => onOpen(e))} onBack={e.open?.file ? undefined : onBack} // a line of the diff is in the changes
          below={e.line === "tests" && run && <RunNow data={data} run={run} onStarted={onTestsStarted} />}>{e.text}</Line>
      ))}
      {note?.missing && <Line look={NOT_RUN} on={open === NOT_RUN_KEY} onOpen={() => onCheck(NOT_RUN_KEY)} onBack={onBack}>
        {plural(lines.gone.length + 1, "check")} did not run: {WHY[note.missing.why]}</Line>}
      {of("running")}
      {anyPassed(data, lines) && (onlyWrong
        ? <Line look={WRONG} on={open === PASSED} onOpen={() => onCheck(PASSED)} onBack={onBack}>{plural(lines.passed.length, "check")} marked wrong</Line>
        : <Line look={MARKS.ok} on={open === PASSED} onOpen={() => onCheck(PASSED)} onBack={onBack}>{passedText(data.checks)}</Line>)}
      {note && <NoteState note={note} role={data.role} choosing={choosing} onAgain={onAgain} />}
    </div>
  );
}

/** Paper "Main window: review, passed checks open", in place of the diff: each check, then the agent's own run. `open`: a
 *  failing check's line, with what it wrote, what did not run, or the passed ones. */
export function ChecksPane({ data, note, lines, open, busy, load, onProblem, onMark, onBack }: {
  data: ReviewData;
  note: ReviewerNote | null;
  lines: Lines;
  open: string;
  busy: boolean;
  load: (e: Evidence) => Promise<OpenStep>; // the agent's own run
  onProblem: (e: unknown) => void;
  onMark: (e: Evidence, undo: boolean) => void;
  onBack: () => void;
}) {
  useEscape(onBack);
  const one = data.checks.find((c) => `check:${c.id}` === open);
  const missing = open === NOT_RUN_KEY ? note?.missing : undefined;
  const checks = missing ? [] : one ? [one] : data.checks.filter((c) => c.state === "ok");
  const rows = missing ? lines.gone : !one ? lines.passed : one.id === "tests" && lines.beside ? [lines.beside] : [];
  const own = rows.find((e) => e.line === "tests" && e.open?.step);
  const [step, setStep] = useState<OpenStep | null>(null);
  useEffect(() => { // also when its note arrives after the pane opened
    let stopped = false;
    setStep(null);
    if (own) load(own).then((s) => !stopped && setStep(s), (e: unknown) => !stopped && onProblem(e));
    return () => { stopped = true; };
  }, [open, own?.row, data.tip]); // eslint-disable-line react-hooks/exhaustive-deps -- the rest is new on every render
  // asked again when the tests end or run on newer commits, when the starting branch begins to conflict, and when the agent's turn ends: its lint is read from it
  const ran = data.checks.find((c) => c.id === "tests");
  const about = [data.team, data.role, data.tip, ran?.state, ran?.with, data.checks.find((c) => c.id === "conflicts")?.state, data.agent.working].join();
  const [got, setGot] = useState<{ about: string; headline: Headline } | null>(null);
  usePoll(async (live) => {
    const h = await reviewerHeadline(data.team, data.role).catch(() => null); // a failed read is tried again
    if (h && live()) setGot({ about, headline: h });
    return h?.tip === data.tip ? false : undefined;
  }, 5000, [about], !one && !missing);
  const headline = got?.about === about && got.headline.tip === data.tip ? got.headline : null;
  const not = !one && !missing && notChecked(headline, data);
  // the agent's run stands last, next to its step
  const inOrder = [...rows.filter((e) => !e.wrong && e.line !== "tests"), ...rows.filter((e) => !e.wrong && e.line === "tests"), ...rows.filter((e) => e.wrong)];
  const detail = one?.detail.trim();
  return (
    <div className="step-area">
      <div className={`pane-checks${detail || step ? " over" : ""}`}>
        {checks.map((c) => <PaneCheck key={c.id} look={MARKS[c.state]}>{c.id === "tests" ? ranText(c, data.tip) : rich(c.id, c.text)}</PaneCheck>)}
        {inOrder.map((e) => (
          <PaneCheck key={e.key} look={lookOf(e)} wrong={e.wrong} quiet={e.mark === "matches" && !warns(e)}
            end={!e.wrong && e.open && <TextAction size="sm" align="end" disabled={busy} onClick={() => onMark(e, false)}>This {called(e)} is wrong</TextAction>}
            below={e.wrong && <MarkedWrong e={e} busy={busy} onUndo={() => onMark(e, true)} />}>{e.text}</PaneCheck>
        ))}
        {!one && !missing && headline?.lint && <PaneCheck look={MARKS.ok}>Lint passed in <code>{data.role}</code>’s session</PaneCheck>}
        {missing && <PaneCheck look={NOT_RUN}>{MISSING(missing)}</PaneCheck>}
        {not && <PaneCheck look={NOT_CHECKED}>{withCode(not)}</PaneCheck>}
        {note?.session?.started && <p className="pane-session">Read: the {note.session.started} session</p>}
      </div>
      {detail && <pre className="step-output wraps">{detail}</pre>}
      {step && <StepBody step={step} role={data.role} />}
    </div>
  );
}

/** `quiet`: its action shows on pointing and on keyboard focus. */
const PaneCheck = ({ look, wrong, quiet, end, below, children }: { look: Look; wrong?: boolean; quiet?: boolean; end?: ReactNode; below?: ReactNode; children: ReactNode }) => (
  <div className={`pane-check${wrong ? " wrong" : quiet ? " quiet" : ""}`}>
    <div className={`ui-check ${look.state}`}>
      <span className="mark"><StatusMark state={look.state} label={look.label} /></span>
      <span className="text">{children}</span>
      {end}
    </div>
    {below && <div className="check-below">{below}</div>}
  </div>
);

export const MarkedWrong = ({ e, busy, onUndo }: { e: Evidence; busy: boolean; onUndo: () => void }) => (
  <span className="marked-wrong"><span>You marked this {called(e)} wrong</span><TextAction size="sm" disabled={busy} onClick={onUndo}>Undo</TextAction></span>
);

/** The files an open review lists before "Show all 14 files". */
const FEW = 5;

/** One list of the changed files, each with what is known about it under its path. */
export function FileList({ files, unread, open, shows, onPick }: {
  files: { path: string; add: number; del: number; note: ReactNode }[]; open: string | undefined;
  unread?: boolean; // git could not list them all
  shows: boolean; // its changes show now, not a check or a step
  onPick: (path: string) => void;
}) {
  const [all, setAll] = useState(false);
  const few = files.slice(0, FEW);
  const opened = files.find((f) => f.path === open);
  const shown = all ? files : !opened || few.includes(opened) ? few : [...few.slice(0, -1), opened];
  return (
    <div className="side-group files" role="group" aria-label="Files">
      {shown.map((f) => (
        <button key={f.path} type="button" className={`file${shows && f === opened ? " on" : ""}`} aria-current={shows && f === opened} onClick={() => onPick(f.path)}>
          <span className="file-line"><span className="file-path">{f.path}</span><Counts {...f} /></span>
          {f.note && <span className="file-note">{f.note}</span>}
        </button>
      ))}
      {shown.length < files.length && <TextAction size="sm" className="all-files" onClick={() => setAll(true)}>Show all {files.length} files</TextAction>}
      {files.length === 0 && !unread && <p className="nothing">No changes yet.</p>}
    </div>
  );
}

export const Counts = ({ add, del }: { add: number; del: number }) => (
  <span className="count">{add > 0 && <i className="add">+{add}</i>} {del > 0 && <i className="del">−{del}</i>}</span>
);

/** The changed files: those with a changed test or open comments first, then those no step edited. */
export function notedFiles(data: ReviewData, outside: Lines["outside"]) {
  return data.files.map((f, i) => {
    // a comment on a file outside the change shows over the first file, as FileDiff has it
    const comments = data.notes.filter((n) => n.file === f.path || (i === 0 && !data.files.some((g) => g.path === n.file))).length;
    const unseen = outside && !outside.e.wrong && outside.files.includes(f.path);
    const parts: ReactNode[] = [
      f.test_changed && "Existing test changed",
      unseen && (warns(outside.e) ? <>No step by <code>{data.role}</code> edited it</> : <span className="unsure">Cannot tell whether <code>{data.role}</code> edited it</span>),
      comments > 0 && plural(comments, "comment"),
    ].filter(Boolean);
    return { ...f, rank: f.test_changed || comments ? 0 : unseen ? 1 : 2, note: parts.length ? parts.map((p, j) => <span key={j}>{j > 0 && " · "}{p}</span>) : null };
  }).sort((a, b) => a.rank - b.rank);
}
