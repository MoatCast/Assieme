import { useEffect, useRef, useState, type ReactNode } from "react";
import { parseDiff } from "react-diff-view";
import {
  agentWork, findingsList, isNotAvailableYet, openLink, reviewAsk, reviewResolve, reviewCommitUnsaved, reviewCompare, reviewConflicts, reviewDiscard, reviewEditor, reviewGet,
  reviewNote, reviewPullRequest, reviewUnsaved, reviewerStep,
  type DiscardResult, type Fact, type MergeResult, type ReviewCheck, type ReviewData, type ReviewView,
} from "./bridge";
import Details, { splitDetail } from "./Details";
import { EvidenceNote } from "./EvidenceNote";
import { discardLine, unmergedFixes } from "./findingText";
import { HELD } from "./MessageWaiting";
import { fileIn, firstLine, FileDiff, StepPane, ViewPane, type OpenStep } from "./ReviewDiff";
import { PreviewGroup, usePreviews } from "./Preview";
import { TestQuestion, testsSub } from "./ReviewTests";
import { AssiemeBadge, Key, MenuButton, MenuItem, Notice, Sheet, Spinner, StatusMark, TextAction, TextField, type Mark } from "./ui";
import "./Review.css";
import { andList, clock, errorText, NOT_YET, plural } from "./format";
import { fileList, MergeFailed, undoUntil, undoWhen, useMerge } from "./useMerge";
import { usePoll } from "./usePoll";

const Refused = ({ text }: { text: string }) => {
  const { message, detail } = splitDetail(text);
  return <div className="refused">{message} <Details text={detail} /></div>;
};
const words = (e: unknown) => (isNotAvailableYet(e) ? NOT_YET : errorText(e));

/** Paper's StatusMark for each check; the label is what a screen reader says before the check's words. */
const MARKS: Record<ReviewCheck["state"], { state: Mark; label: string }> = {
  ok: { state: "done", label: "Passed" }, bad: { state: "failed", label: "Problem" }, warn: { state: "note", label: "Note" },
  running: { state: "checking", label: "Running" }, none: { state: "note", label: "Not checked" },
};

/** File names inside a check's words are set in the code face, as in Paper. */
function rich(id: string, text: string): ReactNode {
  const conflicts = id === "conflicts" && text.match(/^(Conflicts with \S+ in )(.+)$/);
  if (conflicts) return <>{conflicts[1]}<code>{conflicts[2]}</code></>;
  const also = text.match(/^(\S+) also changed (.+)$/);
  if (also) return <><code>{also[1]}</code> also changed <code>{also[2]}</code></>;
  const dirty = text.match(/^(\S+)( has uncommitted edits in its copy)$/);
  if (dirty) return <><code>{dirty[1]}</code>{dirty[2]}</>;
  return text;
}

function ReviewCheckRow({ check, links, sub }: { check: ReviewCheck; links?: ReactNode; sub?: ReactNode }) {
  const mark = MARKS[check.state];
  return (
    <>
      <div className={`check check-${check.state}`}>
        <span className="check-mark"><StatusMark state={mark.state} label={mark.label} /></span>
        <div className="check-body"><span>{rich(check.id, check.text)}{sub}</span>{links}</div>
      </div>
      {check.detail && <pre className="check-detail">{check.detail}</pre>}
    </>
  );
}

/** Below this width the panel stacks, as Paper "Narrow window 750: review": a summary strip over the diff. */
const NARROW = 640;

export { undoWhen };

type Dialog = "ask" | "discard" | "merge" | "pull" | null;

const COMMIT = "Commit the uncommitted edits in your copy, so your work can be merged. Make no other changes.";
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
  const [cited, setCited] = useState<{ file: string; line: number } | null>(null); // the diff line a note's citation opened
  const [agentTests, setAgentTests] = useState<Fact | undefined>(); // the evidence note's tests fact: the agent's last run
  const [narrow, setNarrow] = useState(false);
  const [committing, setCommitting] = useState<"asked" | "working" | null>(null); // the agent was asked to commit its edits
  const [mergeTip, setMergeTip] = useState(""); // the commit the question about the tests was asked for
  const [reopens, setReopens] = useState(""); // the findings this work fixes, which a discard opens again
  const root = useRef<HTMLDivElement>(null);
  const loaded = useRef(false);
  const pv = usePreviews(pollMs);

  useEffect(() => {
    const el = root.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([e]) => setNarrow(e.contentRect.width < NARROW));
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  useEffect(() => { if (dialog === "ask") document.getElementById("review-request")?.focus(); }, [dialog]); // after Sheet's own focus

  const refresh = usePoll(async (live) => {
    try {
      const d = await reviewGet(team, role, !loaded.current);
      if (live()) {
        if (!loaded.current) setProblem(""); // an action's refusal stays; only a failed first load clears here
        loaded.current = true;
        setData(d);
        setCheckedAt(clock(new Date()));
      }
    } catch (e) {
      if (live() && !loaded.current) setProblem(words(e)); // later blips: the last good view stays
    }
  }, pollMs, [team, role]);

  // Asked to commit its edits: over once they are committed, or once the agent has worked and stopped with them still there.
  useEffect(() => {
    setCommitting((was) => !was || !data?.unsaved || data.unsaved === "commit" ? null
      : data.agent.working ? "working" : was === "working" ? null : was);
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
  const m = useMerge({ team, role, base: data?.base ?? "", onMerged, onAsked: asked, onProblem: (e) => { setProblem(words(e)); refresh(); } });
  const busy = acting || m.busy;

  // Paper "Main window: review in the panel": back to the agent, then the task.
  const crumbs = (
    <div className="crumbs">
      <button type="button" className="crumb" onClick={onBack}>‹ <code>{from}</code></button>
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
  const check = (id: string) => data.checks.find((c) => c.id === id);
  const blocked = check("conflicts")?.state === "bad" || check("base")?.state === "bad" || !!check("uncommitted") || data.ahead === 0;
  const testCheck = check("tests");
  const tests = testCheck?.state;
  const working = data.agent.working;
  const merge = (tip: string, force: boolean) => {
    setDialog(null);
    setProblem("");
    void m.merge(tip, force);
  };
  const edits = data.uncommitted ?? []; // the person's own, which Merge asks to commit first
  const claim = data.claim_check?.state === "pending";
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
  const askTests = () => askFor(testCheck?.detail
    ? `${testCheck.text}. ${testCheck.command ? `Assieme ran \`${testCheck.command}\`, and its` : "The"} output ends with:\n\n${testCheck.detail}\n\nPlease fix this and commit.`
    : `${testCheck?.text}. Please fix this and commit.`);
  const askCommit = (text: string) => act(async () => {
    const r = await reviewAsk(team, role, text);
    if (!r.waiting) setCommitting("asked");
    asked(r);
  });
  const show = (get: () => Promise<ReviewView | OpenStep>) => act(async () => setView(await get()));
  const pick = (path: string) => { setView(null); setCited(null); setPicked(path); };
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
  const follow = (c: ReviewCheck): ReactNode => {
    if (c.id === "tests" && c.state === "bad") return link(`Ask ${role} to fix it`, askTests);
    if (c.id === "conflicts" && c.state === "bad") return <>
      {link("Show conflicts ›", () => void show(() => reviewConflicts(team, role)))}
      {link(`Ask ${role} to resolve it`, () => void act(async () => asked(await reviewResolve(team, role))))}
    </>;
    if (c.id === "uncommitted") return <>
      {link("Show uncommitted edits ›", () => void show(() => reviewUnsaved(team, role)))}
      {data.unsaved === "ask" && !committing && link(`Ask ${role} to commit them`, () => void askCommit(COMMIT))}
    </>;
    return null;
  };
  const showStep = (row: number, n: number, when: string | null) =>
    void show(async () => ({ ...await reviewerStep(team, role, data.tip, row), n, when }));

  // The footer, from Paper "Review: footer": the consequence over the keys, the key for the next step filled.
  const until = undoUntil();
  const failing = testCheck?.failed ?? 0;
  const ran = failing + (testCheck?.passed ?? 0);
  const failWords = failing ? `${plural(failing, "test")} ${failing === 1 ? "fails" : "fail"} in this copy` : "The tests fail in this copy";
  const caption = `Merging stops ${role} and cleans up its copy. You can undo it until ${until}.`;
  const me = <code>{role}</code>;
  const spin = (text: ReactNode) => <><Spinner label={null} /><span>{text}</span></>;
  const unsaved = data.unsaved ?? null;
  const resolving = unsaved === "resolving" || (unsaved === "finish" && !!committing);
  const line = claim ? spin("Checking on main…")
    : resolving ? spin(<>{me} is resolving the conflict…</>)
    : committing && unsaved ? spin(<>{me} is committing its edits…</>)
    : unsaved === "finish" ? <>{me} has stopped in the middle of a merge in its copy.</>
    : unsaved === "ask" ? <>{me} has uncommitted edits, which this merge would leave out.</>
    : unsaved === "commit" ? <>{me} has stopped and left uncommitted edits. Assieme can commit them for you to review.</>
    : open === 0 && tests === "bad"
    ? <>{failing ? `${failing} of ${ran} tests fail` : "The tests fail"}. Merge asks first, in “{failWords}”.</>
    : open === 0 && check("uncommitted") ? <>{me} has uncommitted edits in its copy.</>
    : open === 0 && edits.length ? <>You have uncommitted edits in {edits.length > 3 ? `${edits.length} files` : fileList(edits)}. Merge asks to commit them first.</>
    : open === 0 && data.reading ? <><code>{data.reading}</code> is still reading. You can merge now, and undo it until {until}.</>
    : caption;
  const nextKey = unsaved ? (resolving || committing ? null
      : unsaved === "ask" ? <Key kind="primary" disabled={busy} onClick={() => askCommit(COMMIT)}>Ask {role} to commit them</Key>
      : unsaved === "finish" ? <Key kind="primary" disabled={busy} onClick={() => askCommit(FINISH)}>Ask {role} to finish it</Key>
      : <Key kind="primary" disabled={busy} onClick={() => act(async () => { await reviewCommitUnsaved(team, role, data.tip); refresh(); })}>Commit its edits</Key>)
    : open > 0 ? <Key kind="primary" disabled={busy} onClick={fixAll}>Ask {role} to fix {plural(open, "comment")}</Key>
    : tests === "bad" ? <Key kind="primary" disabled={busy} onClick={askTests}>Ask {role} to fix it</Key>
    : null;
  const mergeOff = blocked || claim || !!unsaved;
  const mergeKey = (
    <Key kind={nextKey || data.reading ? "secondary" : "primary"} disabled={busy || mergeOff}
      onClick={() => {
        if (tests !== "bad" && tests !== "running" && tests !== "none" && !working) return merge(data.tip, false);
        setMergeTip(data.tip);
        setDialog("merge");
      }}>
      Merge into {data.base}
    </Key>
  );
  const discard = () => {
    setReopens("");
    setDialog("discard");
    findingsList(team).then((f) => setReopens(discardLine(unmergedFixes(f.findings, [role]))), () => {}); // the sheet stands without the line
  };
  const discardLabel = `Discard ${role}’s work…`;

  const checks = data.checks.map((c) => c.id === "own-files" && c.state === "warn"
    ? c.text.split("; ").map((seg) => {
      const other = seg.match(/^(\S+) also changed/)?.[1];
      return <ReviewCheckRow key={seg} check={{ ...c, text: seg }}
        links={other && link(`Compare with ${other} ›`, () => void show(() => reviewCompare(team, role, other)))} />;
    })
    : c.id === "tests" && c.ask ? <TestQuestion key={c.id} team={team} onSet={() => refresh()} />
    : <ReviewCheckRow key={c.id} check={c} links={follow(c)} sub={c.id === "tests" ? testsSub(c, role, agentTests, showStep) : undefined} />);
  const comments = open > 0 && (
    <div className="check check-warn">
      <span className="check-mark"><StatusMark state="note" label="Note" /></span>
      <div className="check-body"><span>{plural(open, "reviewer comment")} open</span>
        {link("Show ›", () => pick(data.notes[0].file))}</div>
    </div>
  );
  const evidence = (
    <EvidenceNote key={data.tip} team={team} role={role} tip={data.tip} stepOpen={!!view && !("diff" in view)}
      onShowStep={showStep}
      onShowDiff={(path, line) => { pick(path); setCited({ file: path, line }); }}
      onNote={(n) => setAgentTests(n?.facts.find((f) => f.kind === "tests"))} onTestsStarted={() => refresh()} />
  );
  const counts = (f: { add: number; del: number }) => (
    <span className="count">{f.add > 0 && <i className="add">+{f.add}</i>} {f.del > 0 && <i className="del">−{f.del}</i>}</span>
  );
  const checkedLine = checkedAt && (
    <div className="checked"><AssiemeBadge /><span>Checked by Assieme at {checkedAt}{narrow && <> · {plural(data.ahead, "change")} · {plural(data.files.length, "file")}</>}</span></div>
  );

  return (
    <div className={`review${narrow ? " narrow" : ""}`} ref={root}>
      <div className="review-head">
        {crumbs}
        <MenuButton label={<Dots />} className="ui-icon-button" ariaLabel="More" align="end" width={312}>
          <MenuItem onSelect={() => askFor("")}>Ask for changes</MenuItem>
          <MenuItem disabled={busy || data.ahead === 0} onSelect={() => (saved.length ? setDialog("pull") : void pullRequest())}>Open pull request</MenuItem>
          {narrow && <MenuItem disabled={busy} onSelect={discard}>{discardLabel}</MenuItem>}
        </MenuButton>
      </div>
      {problem && <Refused text={problem} />}
      <div className="review-body">
        {narrow ? (
          <div className="review-strip">
            {checkedLine}
            <div className="strip-checks">{checks}{comments}</div>
            {m.failed && <MergeFailed failed={m.failed} />}
            {evidence}
            <PreviewGroup team={team} role={role} pv={pv} />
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
              <div className="by">By <code>{role}</code>, on its own copy<br />{plural(data.ahead, "change")} · {plural(data.files.length, "file")}</div>
            </div>
            <div className="side-group">
              {checkedLine}
              {checks}
              {comments}
              {m.failed && <MergeFailed failed={m.failed} />}
            </div>
            {evidence}
            <PreviewGroup team={team} role={role} pv={pv} />
            <div className="side-group files">
              <h2>Files</h2>
              {data.files.map((f) => (
                <button key={f.path} type="button" className={`file${f === file ? " on" : ""}`} aria-current={f === file}
                  onClick={() => pick(f.path)}>
                  <span className="file-path">{f.path}</span>{counts(f)}
                </button>
              ))}
              {data.files.length === 0 && <p className="nothing">No changes yet.</p>}
            </div>
          </aside>
        )}
        <main className="review-main">
          {view ? ("diff" in view ? <ViewPane view={view} onBack={() => setView(null)} /> : <StepPane step={view} onBack={() => setView(null)} />) : (
            <>
              {data.too_big && <p className="diff-message">This diff is too big to show here. Open it in your editor.</p>}
              {file && (
                <>
                  <div className="file-head">
                    <span className="file-name">{file.path}</span>
                    {counts(file)}
                    <div className="grow" />
                    <button type="button" className="open-editor" disabled={file.missing} onClick={() => act(() => {
                      const parsed = data.diff ? fileIn(parseDiff(data.diff), file.path) : undefined;
                      return reviewEditor(team, role, file.path, parsed ? firstLine(parsed.hunks) : undefined);
                    })}>Open in editor</button>
                  </div>
                  {!data.too_big && <FileDiff data={data} path={file.path} line={cited?.file === file.path ? cited.line : undefined} busy={busy} onNote={note} />}
                </>
              )}
            </>
          )}
        </main>
      </div>
      <footer className="review-foot">
        {!narrow && <TextAction className="review-discard" disabled={busy} onClick={discard}>{discardLabel}</TextAction>}
        <div className="review-foot-end">
          <p className="review-foot-line">{line}</p>
          <div className="review-keys">{mergeKey}{nextKey}</div>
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
        <Sheet title={tests === "bad" ? failWords : tests === "running" ? "The tests are still running" : tests === "none" ? "The tests did not run" : <><code>{role}</code> is still working</>}
          onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy || mergeOff} onClick={() => merge(mergeTip, true)}>{tests === "bad" && failing ? `Merge with ${plural(failing, "failing test")}` : "Merge anyway"}</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Not yet</Key>
          </>}>
          <p>{tests === "bad" && failing ? `${failing} of ${ran} tests fail. ` : ""}Merging also stops <code>{role}</code> and cleans up its copy. You can undo this until {until}, from its row in Activity.</p>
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
