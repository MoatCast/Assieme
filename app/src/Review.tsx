import { useEffect, useRef, useState, type ReactNode } from "react";
import { parseDiff } from "react-diff-view";
import {
  agentWork, findingsList, isNotAvailableYet, openLink, reviewAsk, reviewResolve, reviewCommitUnsaved, reviewCompare, reviewConflicts, reviewDiscard, reviewEditor, reviewGet,
  reviewNote, reviewPullRequest, reviewUnsaved, reviewerStep,
  type DiscardResult, type MergeResult, type ReviewCheck, type ReviewData, type ReviewView,
} from "./bridge";
import { called, EvidenceNote, evidenceRows, useNote, type Evidence } from "./EvidenceNote";
import { discardLine, unmergedFixes } from "./findingText";
import { HELD } from "./MessageWaiting";
import { fileIn, firstLine, FileDiff, StepPane, ViewPane, type OpenStep } from "./ReviewDiff";
import { PreviewGroup, usePreviews } from "./Preview";
import { ranTogether, TestQuestion, testsSub } from "./ReviewTests";
import { AssiemeBadge, Breadcrumb, Key, MenuButton, MenuItem, Notice, Sheet, Spinner, StatusMark, TextAction, TextField, type Mark } from "./ui";
import "./Review.css";
import { andList, clock, errorText, NOT_YET, plural, didNotFinish } from "./format";
import { fileList, MergeFailed, Refusal, undoUntil, undoWhen, useMerge } from "./useMerge";
import { usePoll } from "./usePoll";

const Refused = ({ text }: { text: string }) => <div className="refused"><div><Refusal text={text} /></div></div>;
const words = (e: unknown) => (isNotAvailableYet(e) ? NOT_YET : errorText(e));

/** Paper's StatusMark for each check; the label is what a screen reader says before the check's words. */
const MARKS: Record<ReviewCheck["state"], { state: Mark; label: string }> = {
  ok: { state: "done", label: "Passed" }, bad: { state: "failed", label: "Problem" }, warn: { state: "note", label: "Note" },
  running: { state: "checking", label: "Running" }, none: { state: "note", label: "Not checked" },
};

/** File names inside a check's words are set in the code face, as in Paper. */
function rich(id: string, text: string): ReactNode {
  const conflicts = id === "conflicts" && text.match(/^(Conflicts with )(\S+) in (.+)$/);
  if (conflicts) return <>{conflicts[1]}<code>{conflicts[2]}</code> in <code>{conflicts[3]}</code></>;
  const also = text.match(/^(\S+) also changed (.+)$/);
  if (also) return <><code>{also[1]}</code> also changed <code>{also[2]}</code></>;
  const dirty = text.match(/^(\S+)( has uncommitted edits in its copy| is still reading)$/);
  if (dirty) return <><code>{dirty[1]}</code>{dirty[2]}</>;
  return text;
}

/** A check that passed, in the few words a narrow review has room for (Paper "Narrow window 750: review"). */
const short = (c: ReviewCheck) => ({
  tests: c.passed ? `${c.passed} of ${c.passed + (c.failed ?? 0)} tests passed` : "Tests passed",
  conflicts: "No conflicts",
  "own-files": "Test files only",
}[c.id] ?? c.text);

/** What the narrow review keeps folded, so the diff is near the top. */
function Fold({ title, open, onOpen, children }: { title: ReactNode; open?: boolean; onOpen?: (open: boolean) => void; children: ReactNode }) {
  return (
    <details className="fold" open={open} onToggle={(e) => onOpen?.(e.currentTarget.open)}>
      <summary>{title} <span aria-hidden="true">›</span></summary>
      {children}
    </details>
  );
}

function ReviewCheckRow({ check, links, sub }: { check: ReviewCheck; links?: ReactNode; sub?: ReactNode }) {
  const mark = MARKS[check.state];
  const [open, setOpen] = useState(false);
  const detail = check.detail.trim(); // a test program's whole error: its first line, until asked for
  const [line] = detail.split("\n");
  const long = line !== detail || detail.length > 60;
  return (
    <>
      <div className={`check check-${check.state}`}>
        <span className="check-mark"><StatusMark state={mark.state} label={mark.label} /></span>
        <div className="check-body"><span>{rich(check.id, check.text)}{sub}</span>{links}</div>
      </div>
      {detail && <pre className={long && !open ? "check-detail folded" : "check-detail"}>{open ? detail : line}</pre>}
      {long && <TextAction size="sm" align="start" className="check-more" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? "Hide details" : "Show details"}</TextAction>}
    </>
  );
}

/** Below this width the panel stacks, as Paper "Narrow window 750: review": a summary strip over the diff. */
const NARROW = 640;

export { undoWhen };

/** The files an open review lists before "Show all 14 files". */
const FEW = 5;

/** The line above Merge and the keys beside it, from Paper "Review: footer": the first reason wins. `next` is the ivory
 *  key, or "changes", the brown one beside an ivory Merge. `asked`: the agent was asked to commit, finish or resolve. */
export function footer(d: ReviewData, s: { comments: number; edits: string[]; until: string; asked: boolean }): {
  line: ReactNode; spin?: boolean; next: "resolve" | "commit" | "finish" | "comments" | "tests" | "changes" | null;
  mergeKind: "primary" | "secondary"; mergeOff: boolean;
} {
  const me = <code>{d.role}</code>;
  const base = <code>{d.base}</code>;
  const check = (id: string) => d.checks.find((c) => c.id === id);
  const bad = (id: string) => (check(id)?.state === "bad" ? check(id) : undefined);
  const wait = (line: ReactNode, spin = false) => ({ line, next: null, mergeKind: "primary" as const, mergeOff: true, ...(spin && { spin }) });
  const first = <T extends string>(next: T, line: ReactNode, mergeOff = true) => ({ line, next, mergeKind: "secondary" as const, mergeOff });

  if (d.claim_check?.state === "pending") return wait(<>Checking on {base}…</>, true);
  const gone = bad("base");
  if (gone) return wait(gone.text);
  const conflict = bad("conflicts");
  if (d.unsaved === "resolving" || (s.asked && (d.unsaved === "finish" || (!d.unsaved && conflict))))
    return wait(<>{me} is resolving the conflict…</>, true);
  if (d.unsaved && s.asked) return wait(<>{me} is committing its edits…</>, true);
  if (d.unsaved === "finish") return first("finish", <>{me} has stopped in the middle of a merge in its copy.</>);
  if (d.unsaved === "ask") return first("commit", <>{me} has uncommitted edits, which this merge would leave out.</>);
  if (d.unsaved === "commit") return first("commit", <>{me} has stopped and left uncommitted edits. Assieme can commit them for you to review.</>);
  if (conflict && d.container) return wait(<>{me} works in a container. Merge {base} into its branch with git, then merge here.</>);
  if (conflict) {
    const files = d.conflicts ?? [];
    return first("resolve", !files.length ? <>{rich("conflicts", conflict.text)}.</>
      : <>{me} and {base} both changed {files.length > 3 ? `${files.length} files` : fileList(files)}.</>);
  }
  if (d.ahead === 0) return wait(<>{me} has no changes to merge.</>);
  const left = check("uncommitted");
  if (left && d.copy_on) return wait(<>{me}’s copy is on the branch <code>{d.copy_on}</code>, with uncommitted edits. Switch it back to its own branch to merge.</>);
  if (left) return wait(<>{rich("uncommitted", left.text)}.</>);

  const merging = <>Merging adds {me}’s {d.files.length ? plural(d.files.length, "file") : plural(d.ahead, "change")} to {base}{d.agent.live && <> and stops {me}</>}. You can undo it until {s.until}.</>;
  if (s.comments) return first("comments", merging, false);
  const tests = bad("tests");
  if (tests) return first("tests", <>{tests.failed ? `${tests.failed} of ${tests.failed + (tests.passed ?? 0)} tests fail` : didNotFinish(tests) ? "Some tests did not finish" : "The tests fail"}. You can still merge, after a confirmation.</>, false);
  const on = { next: null, mergeKind: "primary" as const, mergeOff: false };
  const ignored = d.ignored ?? [];
  if (ignored.length) return { ...on, line: <>This merge changes {fileList(ignored)} in your project folder, which git ignores. Move {ignored.length > 1 ? "them" : "it"} first: Merge can’t take {ignored.length > 1 ? "them" : "it"}.</> };
  if (s.edits.length) return { ...on, line: <>You have uncommitted edits in {s.edits.length > 3 ? `${s.edits.length} files` : fileList(s.edits)}. Merge asks to commit them first.</> };
  if (d.reading) return { ...on, mergeKind: "secondary", line: <><code>{d.reading}</code> is still reading. You can merge now, and undo it until {s.until}.</> };
  return { ...on, line: merging, next: "changes" };
}

type Dialog = "ask" | "discard" | "merge" | "pull" | null;

const COMMIT = "Commit the uncommitted edits in your copy, new files too, so your work can be merged. Make no other changes.";
const FINISH = "Finish the merge in your copy, so your work can be merged. Make no other changes.";

/** Review, from Paper "Review: states" and "Main window: review in the panel": one agent's copy, its checks and diff,
 *  and what to do with it in a footer pinned under the diff. */
export default function Review({ team, role, pollMs = 5000, from = role, onBack, onMerged, onDiscarded }: {
  team: string;
  role: string;
  pollMs?: number;
  from?: string;
  onBack: () => void;
  onMerged: (result: MergeResult) => void;
  /** `result` carries the Activity row whose Undo brings the work back, and until when. */
  onDiscarded: (text: string, result: DiscardResult) => void;
}) {
  const [data, setData] = useState<ReviewData | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [problem, setProblem] = useState("");
  const [sent, setSent] = useState("");
  const [dialog, setDialog] = useState<Dialog>(null);
  const [request, setRequest] = useState("");
  const filled = useRef(""); // what the request was filled with: words the person did not write
  const [acting, setBusy] = useState(false);
  const [title, setTitle] = useState<string | null>(null); // the agent's task, from its board card
  const [checkedAt, setCheckedAt] = useState("");
  const [view, setView] = useState<ReviewView | OpenStep | null>(null);
  const page = useRef<(() => Promise<ReviewView>) | null>(null); // reads the open page of edits or conflicts again
  const [cited, setCited] = useState<{ file: string; line: number } | null>(null); // the diff line a note's citation opened
  const [proof, setProof] = useState<string | null>(null); // the evidence row whose proof shows in the main pane
  const [narrow, setNarrow] = useState(false);
  const [handed, setHanded] = useState<{ working: boolean; at: number } | null>(null); // the agent was asked to commit, finish or resolve
  const [reopened, setReopened] = useState(false); // the choice of who checks claims, from the menu
  const [unfolded, setUnfolded] = useState(false); // narrow: the evidence is
  const [all, setAll] = useState(false); // every file is listed
  const [mergeTip, setMergeTip] = useState(""); // the commit the question about the tests was asked for
  const [reopens, setReopens] = useState(""); // the findings this work fixes, which a discard opens again
  const root = useRef<HTMLDivElement>(null);
  const loaded = useRef(false);
  const pv = usePreviews(pollMs);
  const { note: evidenceNote, again, mark } = useNote(team, role, data?.tip);
  useEffect(() => setProof(null), [data?.tip]); // another commit has other rows

  useEffect(() => {
    const el = root.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([e]) => setNarrow(e.contentRect.width < NARROW));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  useEffect(() => { if (dialog === "ask") document.getElementById("review-request")?.focus(); }, [dialog]); // after Sheet's own focus

  const since = useRef(0); // a look that began before this is out of date
  const look = usePoll(async (live) => {
    const began = Date.now();
    try {
      const d = await reviewGet(team, role, !loaded.current);
      if (live() && began >= since.current) {
        since.current = began;
        if (!loaded.current) setProblem(""); // an action's refusal stays; only a failed first load clears here
        loaded.current = true;
        setData(d);
        setCheckedAt(clock(new Date()));
      }
    } catch (e) {
      if (live() && !loaded.current) setProblem(words(e)); // later blips: the last good view stays
    }
  }, pollMs, [team, role]);
  /** Looks again after a change; a look already out read the time before it. */
  const refresh = () => { since.current = Date.now(); look(); };

  // Handed to the agent: over once its copy is clean, or once it has worked and stopped with the edits still there. An agent that
  // was never seen at work (done between two looks, or at a question) gives the key back after a minute.
  useEffect(() => {
    setHanded((was) => !was || !data?.unsaved || data.unsaved === "commit" ? null
      : data.agent.working ? { ...was, working: true } : was.working || since.current - was.at > 60_000 ? null : was);
  }, [data]);

  // An open page of edits or conflicts follows the copy.
  useEffect(() => {
    const get = page.current;
    get?.().then((v) => {
      if (page.current !== get) return;
      if (!v.files.length) page.current = null; // resolved or committed: back to the changes
      setView(v.files.length ? v : null);
    }, () => {}); // a failed read keeps what is shown
  }, [data]);

  useEffect(() => {
    let stopped = false;
    agentWork(team, role).then((w) => !stopped && setTitle(w.task?.trim() || null), () => {}); // no task: the screen names the agent
    return () => { stopped = true; };
  }, [team, role]);

  /** Every action: one at a time, its refusal shown on the screen, the view fresh afterwards. */
  const act = async (fn: () => Promise<unknown>) => {
    setBusy(true);
    setProblem("");
    try {
      await fn();
      setDialog(null);
    } catch (e) {
      setDialog(null);
      setProblem(words(e));
      refresh();
    } finally {
      setBusy(false);
    }
  };

  const asked = (r: { restarted: boolean; waiting?: boolean }) => {
    setSent(r.waiting ? HELD : r.restarted ? `${role} started again with your request.` : `Sent to ${role}.`);
    refresh();
  };
  /** The agent is to commit, finish or resolve. `begun`: Assieme has started the merge in its copy, so the agent did not
   *  stop halfway through one, also while the message is held. */
  const handOver = (r: { restarted: boolean; waiting?: boolean }, begun: boolean) => {
    if (!r.waiting || begun) setHanded({ working: false, at: Date.now() });
    asked(r);
  };
  // whether Merge must wait depends on the copy alone, not on what the footer's sentence counts
  const mustWait = !!data && footer(data, { comments: 0, edits: [], until: "", asked: !!handed }).mergeOff;
  const m = useMerge({ team, role, base: data?.base, off: mustWait, onMerged, onAsked: (r) => handOver(r, true), onProblem: (e) => { setProblem(words(e)); refresh(); } });
  const busy = acting || m.busy;
  const { clear } = m;
  useEffect(() => { if (data?.uncommitted?.length === 0) clear(); }, [data]); // eslint-disable-line react-hooks/exhaustive-deps -- its card is about edits that are gone

  // Paper "Main window: review in the panel": back to the agent, then the task.
  const crumbs = (
    <div className="crumbs">
      <Breadcrumb mono label={from} onClick={onBack} />
      <span className="crumb-sep">/</span>
      <strong>{title ?? data?.project ?? team}</strong>
    </div>
  );
  if (!data)
    return (
      <div className="review" ref={root}>
        <div className="review-head">{crumbs}</div>
        {problem && <Refused text={problem} />}
      </div>
    );

  const file = data.files.find((f) => f.path === picked) ?? data.files[0];
  const few = data.files.slice(0, FEW);
  const shown = all ? data.files : !file || few.includes(file) ? few : [...few.slice(0, -1), file];
  const check = (id: string) => data.checks.find((c) => c.id === id);
  const testCheck = check("tests");
  const tests = testCheck?.state;
  const working = data.agent.working;
  const merge = (tip: string, force: boolean) => {
    setDialog(null);
    setProblem("");
    void m.merge(tip, force);
  };
  const open = data.notes.length; // reviewer comments not yet sent or ignored
  const note = (id: string, action: "fix" | "ignore") => act(async () => {
    const r = await reviewNote(team, role, id, action);
    if (action === "fix") setSent(r.waiting ? HELD : `Sent the note to ${role}.`);
    refresh();
  });
  const fixAll = () => act(async () => {
    let waiting = false;
    for (const n of data.notes) if ((await reviewNote(team, role, n.id, "fix")).waiting) waiting = true;
    setSent(waiting ? HELD : open === 1 ? `Sent the note to ${role}.` : `Sent ${open} notes to ${role}.`);
    refresh();
  });
  const askFor = (words: string) => {
    if (!request.trim() || request === filled.current) setRequest(filled.current = words);
    setDialog("ask");
  };
  const both = ranTogether(testCheck?.with);
  const askTests = () => askFor(testCheck?.detail
    ? `${testCheck.text}.${both} ${testCheck.command ? `Assieme ran \`${testCheck.command}\`, and its` : "The"} output ends with:\n\n${testCheck.detail}\n\nPlease fix this and commit.`
    : `${testCheck?.text}.${both} Please fix this and commit.`);
  const hand = (ask: () => Promise<{ restarted: boolean; waiting?: boolean }>, begun = false) => act(async () => handOver(await ask(), begun));
  const show = (get: () => Promise<ReviewView>) => act(async () => { setView(await get()); page.current = get; setProof(null); });
  const back = () => { page.current = null; setView(null); setProof(null); };
  const pick = (path: string) => { back(); setCited(null); setPicked(path); };
  const rows = evidenceNote ? evidenceRows(evidenceNote, role) : [];
  /** A row of the evidence opens its proof: a file of the diff, a step, or the agent's message. */
  const openRow = (e: Evidence) => {
    const o = e.open!;
    if (o.file) {
      pick(o.file);
      if (o.line) setCited({ file: o.file, line: o.line });
      return setProof(e.key);
    }
    void act(async () => {
      page.current = null;
      const s = await reviewerStep(team, role, data.tip, o.message ?? e.row!);
      setView({ ...s, n: o.step ?? 0, when: o.at ?? null, by: o.message === undefined ? undefined : role });
      setProof(e.key);
    });
  };
  const shownRow = rows.find((e) => e.key === proof);
  const wrongKey = shownRow && !shownRow.wrong && (
    <TextAction size="sm" align="end" disabled={busy} onClick={() => void act(() => mark(shownRow))}>This {called(shownRow)} is wrong</TextAction>
  );
  const saved = data.saved ?? [];
  const pullRequest = () => act(async () => {
    setDialog(null); // a refusal shows on the review
    const pr = await reviewPullRequest(team, role, data.tip, saved.length > 0);
    if (pr.url) await openLink(pr.url);
    const also = pr.base_pushed ? ` ${pr.base_pushed} was not on origin, so it was pushed too.` : "";
    setSent((pr.url ? `The pull request is open: ${pr.url}` : pr.detail ?? "") + also);
  });
  const link = (text: string, onClick: () => void) => <TextAction size="sm" className="check-link" disabled={busy} onClick={onClick}>{text}</TextAction>;
  /** The follow-up beside a check that needs one. */
  const until = undoUntil();
  const failing = testCheck?.failed ?? 0;
  const where = testCheck?.with ? `together with ${testCheck.with}` : "in this copy";
  const failWords = failing ? `${plural(failing, "test")} ${failing === 1 ? "fails" : "fail"} ${where}` : didNotFinish(testCheck) ? "Some tests did not finish" : `The tests fail ${where}`;
  const foot = footer(data, { comments: open, edits: data.uncommitted ?? [], until, asked: !!handed });
  const resolve = () => void hand(() => reviewResolve(team, role), true);
  const commit = () => void (data.unsaved === "commit" ? act(async () => { await reviewCommitUnsaved(team, role, data.tip); refresh(); })
    : hand(() => reviewAsk(team, role, COMMIT)));
  const ivory = (text: string, onClick: () => void) => <Key kind="primary" disabled={busy} onClick={onClick}>{text}</Key>;
  const nextKey = foot.next && {
    resolve: () => ivory(`Ask ${role} to resolve it`, resolve),
    commit: () => ivory(data.unsaved === "commit" ? "Commit its edits" : `Ask ${role} to commit them`, commit),
    finish: () => ivory(`Ask ${role} to finish it`, () => void hand(() => reviewAsk(team, role, FINISH))),
    comments: () => ivory(`Ask ${role} to fix ${plural(open, "comment")}`, () => void fixAll()),
    tests: () => ivory(`Ask ${role} to fix it`, askTests),
    changes: () => <Key disabled={busy} onClick={() => askFor("")}>Ask for changes…</Key>,
  }[foot.next]();
  const mergeKey = (
    <Key kind={foot.mergeKind} disabled={busy || foot.mergeOff}
      onClick={() => {
        if (tests !== "bad" && tests !== "running" && tests !== "none" && !working) return merge(data.tip, false);
        setMergeTip(data.tip);
        setDialog("merge");
      }}>
      Merge into {data.base}
    </Key>
  );
  const follow = (c: ReviewCheck): ReactNode => {
    if (c.id === "tests" && c.state === "bad") return link(`Ask ${role} to fix it`, askTests);
    if (c.id === "conflicts" && c.state === "bad") return <>
      {link("Show conflicts ›", () => void show(() => reviewConflicts(team, role)))}
      {foot.next === "resolve" && link(`Ask ${role} to resolve it`, resolve)}
    </>;
    if (c.id === "uncommitted") return <>
      {link("Show uncommitted edits ›", () => void show(() => reviewUnsaved(team, role)))}
      {foot.next === "commit" && data.unsaved === "ask" && link(`Ask ${role} to commit them`, commit)}
    </>;
    return null;
  };
  const discard = () => {
    setReopens("");
    setDialog("discard");
    findingsList(team).then((f) => setReopens(discardLine(unmergedFixes(f.findings, [role]))), () => {}); // the sheet stands without the line
  };
  const discardLabel = `Discard ${role}’s work…`;

  const agentRun = evidenceNote?.facts.find((f) => f.kind === "tests");
  const checks = data.checks.map((c) => (c.none_ran || didNotFinish(c) ? { ...c, state: "none" as const } : c)).map((c) => narrow && c.state === "ok" && !(c.id === "tests" && agentRun?.state === "failed")
    ? <ReviewCheckRow key={c.id} check={{ ...c, text: short(c), detail: "" }} />
    : c.id === "own-files" && c.state === "warn"
    ? c.text.split("; ").map((seg) => {
      const other = seg.match(/^(\S+) also changed/)?.[1];
      return <ReviewCheckRow key={seg} check={{ ...c, text: seg }}
        links={other && link(`Compare with ${other} ›`, () => void show(() => reviewCompare(team, role, other)))} />;
    })
    : c.id === "tests" && c.ask ? <TestQuestion key={c.id} team={team} onSet={() => refresh()} />
    : <ReviewCheckRow key={c.id} check={c} links={follow(c)} sub={c.id === "tests" ? testsSub(c, role, agentRun, () => openRow(rows.find((e) => e.line === "tests")!)) : undefined} />);
  const comments = open > 0 && (
    <div className="check check-warn">
      <span className="check-mark"><StatusMark state="note" label="Note" /></span>
      <div className="check-body"><span>{plural(open, "reviewer comment")} open</span></div>
      {link("Show ›", () => pick(data.notes[0].file))}
    </div>
  );
  const unproven = evidenceNote?.claims_state === "ready" ? rows.filter((e) => e.key.startsWith("claim") && !e.wrong) : [];
  const claims = unproven.length > 0 && (
    <div className="check check-warn">
      <span className="check-mark"><StatusMark state="note" label="Note" /></span>
      <div className="check-body"><span>{plural(unproven.length, "claim")} {unproven.length === 1 ? "has" : "have"} no evidence</span></div>
      {unproven[0].open && link("Show ›", () => openRow(unproven[0]))}
    </div>
  );
  const evidence = evidenceNote && (
    <EvidenceNote key={data.tip} team={team} role={role} note={evidenceNote} open={proof} onOpen={openRow} onUndo={(e) => void act(() => mark(e, true))}
      onAgain={again} reopened={reopened} onReopened={setReopened} onTestsStarted={() => refresh()} />
  );
  const counts = (f: { add: number; del: number }) => (
    <span className="count">{f.add > 0 && <i className="add">+{f.add}</i>} {f.del > 0 && <i className="del">−{f.del}</i>}</span>
  );
  const size = plural(data.ahead, "change") + (data.unread && !data.files.length ? "" : ` · ${plural(data.files.length, "file")}`);
  const checkedLine = checkedAt && (
    <div className="checked"><AssiemeBadge /><span>Checked by Assieme at {checkedAt}{narrow && <> · {size}</>}</span></div>
  );

  return (
    <div className={`review${narrow ? " narrow" : ""}`} ref={root}>
      <div className="review-head">
        {crumbs}
        <MenuButton label={<Dots />} className="ui-icon-button" ariaLabel="More" align="end" width={312}>
          <MenuItem onSelect={() => askFor("")}>Ask for changes…</MenuItem>
          <MenuItem disabled={busy || data.ahead === 0} onSelect={() => (saved.length ? setDialog("pull") : void pullRequest())}>Open pull request</MenuItem>
          {evidenceNote?.state === "ready" && <MenuItem onSelect={() => { setReopened(true); setUnfolded(true); }}>Choose who checks claims…</MenuItem>}
          {narrow && <MenuItem disabled={busy} onSelect={discard}>{discardLabel}</MenuItem>}
        </MenuButton>
      </div>
      {problem && <Refused text={problem} />}
      <div className="review-body">
        {narrow ? (
          <div className="review-strip">
            {checkedLine}
            <div className="strip-checks">{claims}{checks}{comments}</div>
            {m.failed && <MergeFailed failed={m.failed} />}
            {evidence && <Fold title={<>What <code>{role}</code> did</>} open={unfolded} onOpen={setUnfolded}>{evidence}</Fold>}
            <Fold title="Preview" open={pv.of(team, role)?.state === "failed" || undefined}><PreviewGroup team={team} role={role} pv={pv} /></Fold>
            <div className="strip-files" role="group" aria-label="Files">
              {data.files.map((f) => (
                <button key={f.path} type="button" className={`file-chip${f === file ? " on" : ""}`} aria-current={f === file} title={f.path}
                  onClick={() => pick(f.path)}>
                  <span className="file-path">{f.path.split("/").pop()}</span>{counts(f)}
                </button>
              ))}
            </div>
          </div>
        ) : (
          <aside className="review-side">
            <div className="side-group title">
              {title ? <h1 className="named">{title}</h1> : <h1>{role}</h1>}
              <div className="by">By <code>{role}</code>, on its own copy<br />{size}</div>
            </div>
            <div className="side-group">
              {checkedLine}
              {claims}
              {checks}
              {comments}
              {m.failed && <MergeFailed failed={m.failed} />}
            </div>
            <div className="side-group files">
              <h2>Files</h2>
              {shown.map((f) => (
                <button key={f.path} type="button" className={`file${f === file ? " on" : ""}`} aria-current={f === file}
                  onClick={() => pick(f.path)}>
                  <span className="file-path">{f.path}</span>{counts(f)}
                </button>
              ))}
              {shown.length < data.files.length && <TextAction size="sm" className="all-files" onClick={() => setAll(true)}>Show all {data.files.length} files</TextAction>}
              {data.files.length === 0 && !data.unread && <p className="nothing">No changes yet.</p>}
            </div>
            {evidence}
            <PreviewGroup team={team} role={role} pv={pv} />
          </aside>
        )}
        <main className="review-main">
          {view ? ("diff" in view ? <ViewPane view={view} onBack={back} /> : <StepPane step={view} end={wrongKey} onBack={back} />) : (
            <>
              {data.too_big && <p className="diff-message">This diff is too big to show here. Open it in your editor.</p>}
              {data.unread && <p className="diff-message">Assieme couldn’t read the changes. Open Review again to try again.</p>}
              {file && (
                <>
                  <div className="file-head">
                    <span className="file-name">{file.path}</span>
                    {counts(file)}
                    <div className="grow" />
                    {wrongKey}
                    <TextAction size="sm" align="end" disabled={file.missing} onClick={() => act(() => {
                      const parsed = data.diff ? fileIn(parseDiff(data.diff), file.path) : undefined;
                      return reviewEditor(team, role, file.path, parsed ? firstLine(parsed.hunks) : undefined);
                    })}>Open in editor</TextAction>
                  </div>
                  {!data.too_big && !data.unread && <FileDiff data={data} path={file.path} line={cited?.file === file.path ? cited.line : undefined} busy={busy} onNote={note} />}
                </>
              )}
            </>
          )}
        </main>
      </div>
      <footer className="review-foot">
        {!narrow && <TextAction className="review-discard" disabled={busy} onClick={discard}>{discardLabel}</TextAction>}
        <div className="review-foot-end">
          <p className="review-foot-line">{foot.spin && <Spinner label={null} />}<span>{foot.line}</span></p>
          <div className="review-keys">{foot.next === "changes" ? <>{nextKey}{mergeKey}</> : <>{mergeKey}{nextKey}</>}</div>
        </div>
      </footer>

      {dialog === "ask" && (
        <Sheet size="md" close title={<>What should <code>{role}</code> change?</>} onClose={() => !busy && setDialog(null)}
          actions={<>
            <TextAction size="sm" disabled={busy} onClick={() => setDialog(null)}>Cancel</TextAction>
            <Key kind="primary" disabled={busy || !request.trim()} onClick={() => act(async () => {
              const r = await reviewAsk(team, role, request);
              setRequest(filled.current = "");
              asked(r);
            })}>Send to {role}</Key>
          </>}>
          <TextField id="review-request" aria-label="Your request" lines={4} value={request} onChange={setRequest} />
        </Sheet>
      )}
      {dialog === "discard" && (
        <Sheet title={<>Discard <code>{role}</code>’s work?</>} onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy} onClick={() => act(async () => {
              const r = await reviewDiscard(team, role, data.tip);
              onDiscarded(r.problem ?? (r.undo_until ? `Discarded ${role}’s work. Undo stays in Activity until ${undoWhen(new Date(r.undo_until))}.`
                : `Discarded ${role}’s work.`), r);
            })}>Discard {plural(data.ahead, "change")}</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Keep it</Key>
          </>}>
          {reopens && <p className="reopens">{reopens}</p>}
          <p>This stops <code>{role}</code> and removes its copy. Undo brings back its {plural(data.ahead, "change")}{data.container ? "" : " and its uncommitted edits"} until {until}, from its row in Activity.
            {data.container && " Its uncommitted edits are deleted for good, because it works in a container."}</p>
        </Sheet>
      )}
      {dialog === "pull" && (
        <Sheet title="Publish your saved edits too?" onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy} onClick={() => void pullRequest()}>Open pull request</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Not now</Key>
          </>}>
          <p><code>{role}</code> started from edits you saved for this team and haven’t committed, in {andList(saved.length > 4 ? [...saved.slice(0, 3), `${saved.length - 3} more files`] : saved)}. The pull request pushes them to origin with its work.</p>
        </Sheet>
      )}
      {dialog === "merge" && (
        <Sheet title={tests === "bad" ? failWords : tests === "running" ? "The tests are still running" : tests === "none" ? "The tests did not run" : working ? <><code>{role}</code> is still working</> : <>Merge <code>{role}</code>’s work?</>}
          onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy || foot.mergeOff} onClick={() => merge(mergeTip, true)}>{tests === "bad" && failing ? `Merge with ${plural(failing, "failing test")}` : tests === "ok" && !working ? `Merge into ${data.base}` : "Merge anyway"}</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Not yet</Key>
          </>}>
          <p>{tests === "bad" && failing ? <>{failing} of {failing + (testCheck?.passed ?? 0)} tests fail{testCheck?.named && <>, including <code>{testCheck.named}</code></>}. </> : ""}Merging also stops <code>{role}</code> and cleans up its copy. You can undo this until {until}, from its row in Activity.</p>
        </Sheet>
      )}
      {sent && <Notice key={sent} ms={6000} onDone={() => setSent("")}>{sent}</Notice>}
      {m.sheet}
      {pv.sheet}
    </div>
  );
}

/** The ••• of Paper IconButton, as the label of a menu's button. */
const Dots = () => (
  <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
    <g fill="currentColor"><circle cx="3" cy="8" r="1.5" /><circle cx="8" cy="8" r="1.5" /><circle cx="13" cy="8" r="1.5" /></g>
  </svg>
);
