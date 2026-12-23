import { useEffect, useRef, useState, type ReactNode } from "react";
import { parseDiff } from "react-diff-view";
import {
  agentWork, isNotAvailableYet, openLink, reviewAsk, reviewResolve, reviewCompare, reviewConflicts, reviewDiscard, reviewEditor, reviewFolderEdits, reviewGet,
  reviewMerge, reviewNote, reviewPullRequest, reviewUnsaved, reviewerStep,
  type DiscardResult, type Fact, type MergeResult, type ReviewCheck, type ReviewData, type ReviewView,
} from "./bridge";
import Details, { splitDetail } from "./Details";
import { EvidenceNote } from "./EvidenceNote";
import { HELD } from "./MessageWaiting";
import { fileIn, firstLine, FileDiff, StepPane, ViewPane, type OpenStep } from "./ReviewDiff";
import { PreviewGroup, usePreviews } from "./Preview";
import { TestQuestion, testsSub } from "./ReviewTests";
import { AssiemeBadge, Key, MenuButton, MenuItem, Notice, Sheet, StatusMark, TextAction, TextField, type Mark } from "./ui";
import "./Review.css";
import { andList, clock, errorText, NOT_YET, plural } from "./format";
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
  const unsaved = text.match(/^(\S+)( has unsaved edits in its copy)$/);
  if (unsaved) return <><code>{unsaved[1]}</code>{unsaved[2]}</>;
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

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
/** When an undo ends, as Paper writes it: "tomorrow, 14:32". */
export function undoWhen(t: Date, now = new Date()): string {
  const days = Math.round((new Date(t).setHours(0, 0, 0, 0) - new Date(now).setHours(0, 0, 0, 0)) / 86400e3);
  return `${days === 0 ? "today" : days === 1 ? "tomorrow" : DAYS[t.getDay()]}, ${clock(t)}`;
}
const DAY_MS = 24 * 3600e3;

/** Below this width the panel stacks, as Paper "Narrow window 750: review": a summary strip over the diff. */
const NARROW = 640;

type Dialog = "ask" | "discard" | "merge" | "pull" | null;

/** The brain's refusal when the project folder has the person's own uncommitted edits: "This merge changes …, which have
 *  uncommitted edits in your folder" or "Your project folder has uncommitted edits in …". The refusal about the edits a
 *  team started from ("… still has the uncommitted edits this team started from") is shown as the brain words it. */
const FOLDER_REFUSAL = /uncommitted edits in /;

/** The refusal's words with its file names in the code face, as in Paper. */
function withFiles(text: string, files: string[]): ReactNode {
  const names = files.filter(Boolean).sort((a, b) => b.length - a.length).map((f) => f.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  if (!names.length) return text;
  return text.split(new RegExp(`(${names.join("|")})`)).map((part, i) => (i % 2 ? <code key={i}>{part}</code> : part));
}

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
  const [busy, setBusy] = useState(false);
  const [title, setTitle] = useState<string | null>(null); // the agent's task, from its board card
  const [checkedAt, setCheckedAt] = useState("");
  const [view, setView] = useState<ReviewView | OpenStep | null>(null);
  const [cited, setCited] = useState<{ file: string; line: number } | null>(null); // the diff line a note's citation opened
  const [agentTests, setAgentTests] = useState<Fact | undefined>(); // the evidence note's tests fact: the agent's last run
  const [narrow, setNarrow] = useState(false);
  const [refused, setRefused] = useState<string | null>(null); // a merge refused for the project folder's uncommitted edits
  const [folder, setFolder] = useState<string[] | null>(null); // those edits, watched while the refusal stands
  const root = useRef<HTMLDivElement>(null);
  const loaded = useRef(false);
  const forced = useRef(false); // the merge that was refused was sent with Merge anyway: the retry keeps that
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

  // While a merge is refused, watch the folder: the card turns to "can be merged" once its edits are committed.
  usePoll(async (live) => {
    try {
      const { files } = await reviewFolderEdits(team, role);
      if (live()) setFolder(files);
    } catch (e) {
      if (isNotAvailableYet(e)) return false; // an older service: the refusal stands as it was said
    }
  }, pollMs, [team, role, refused], !!refused);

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
  const merge = () => {
    forced.current = dialog === "merge";
    setRefused(null);
    setFolder(null);
    return act(async () => {
      try {
        onMerged(await reviewMerge(team, role, data.tip, forced.current));
      } catch (e) {
        const text = words(e);
        if (!FOLDER_REFUSAL.test(text)) throw e;
        setRefused(text);
      }
    });
  };
  // The folder's uncommitted edits: watched after a refusal, else as the review read them. Merge waits for none.
  const edits = refused ? folder ?? data.uncommitted ?? [] : data.uncommitted ?? [];
  const folderClear = !!refused && folder !== null && folder.length === 0;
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
  const asked = (r: { restarted: boolean; waiting?: boolean }) => {
    setSent(r.waiting ? HELD : r.restarted ? `${role} started again with your request.` : `Sent to ${role}.`);
    refresh();
  };
  const askFor = (words: string) => {
    if (!request.trim() || request === filled.current) setRequest(filled.current = words);
    setDialog("ask");
  };
  const askTests = () => askFor(testCheck?.detail
    ? `${testCheck.text}. ${testCheck.command ? `Assieme ran \`${testCheck.command}\`, and its` : "The"} output ends with:\n\n${testCheck.detail}\n\nPlease fix this and commit.`
    : `${testCheck?.text}. Please fix this and commit.`);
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
    if (c.id === "uncommitted") return link("Show unsaved edits ›", () => void show(() => reviewUnsaved(team, role)));
    return null;
  };
  const showStep = (row: number, n: number, when: string | null) =>
    void show(async () => ({ ...await reviewerStep(team, role, data.tip, row), n, when }));

  // The footer, from Paper "Review: footer": the consequence over the keys, the key for the next step filled.
  const until = undoWhen(new Date(Date.now() + DAY_MS));
  const failing = testCheck?.failed ?? 0;
  const ran = failing + (testCheck?.passed ?? 0);
  const failWords = failing ? `${plural(failing, "test")} ${failing === 1 ? "fails" : "fail"} in this copy` : "The tests fail in this copy";
  const caption = `Merging stops ${role} and cleans up its copy. You can undo it until ${until}.`;
  const line = claim ? <><StatusMark state="checking" label="Checking" /><span>Checking on main…</span></>
    : edits.length > 0 ? "Merge is unavailable until your project folder has no uncommitted edits."
    : open === 0 && tests === "bad"
    ? <>{failing ? `${failing} of ${ran} tests fail` : "The tests fail"}. Merge asks first, in “{failWords}”.</>
    : caption;
  const nextKey = open > 0
    ? <Key kind="primary" disabled={busy} onClick={fixAll}>Ask {role} to fix {plural(open, "comment")}</Key>
    : tests === "bad" ? <Key kind="primary" disabled={busy} onClick={askTests}>Ask {role} to fix it</Key>
    : null;
  const mergeKey = (
    <Key kind={nextKey ? "secondary" : "primary"} disabled={busy || blocked || claim || edits.length > 0}
      onClick={() => (tests === "bad" || tests === "running" || tests === "none" || working ? setDialog("merge") : void merge())}>
      Merge into {data.base}
    </Key>
  );
  const discardLabel = `Discard ${role}’s work…`;

  const checks = data.checks.map((c) => c.id === "own-files" && c.state === "warn"
    ? c.text.split("; ").map((seg) => {
      const other = seg.match(/^(\S+) also changed/)?.[1];
      return <ReviewCheckRow key={seg} check={{ ...c, text: seg }}
        links={other && link(`Compare with ${other} ›`, () => void show(() => reviewCompare(team, role, other)))} />;
    })
    : c.id === "tests" && c.ask ? <TestQuestion key={c.id} team={team} onSet={() => refresh()} />
    : <ReviewCheckRow key={c.id} check={c} links={follow(c)} sub={c.id === "tests" ? testsSub(c, role, agentTests, showStep) : undefined} />);
  // Paper "Review: footer", Merge refused: the report under Checks, and the same card once the folder is clear.
  const refusal = refused && (folderClear ? (
    <div className="merge-report clear" role="status">
      <StatusMark state="done" />
      <p>Your project folder has no uncommitted edits now. <code>{role}</code> can be merged.</p>
    </div>
  ) : (
    <div className="merge-report" role="alert">
      <StatusMark state="needs" label="Needs you" />
      <div>
        <strong>Not merged: your project folder has uncommitted edits</strong>
        <p>{withFiles(refused, edits)}</p>
      </div>
    </div>
  ));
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
          {narrow && <MenuItem disabled={busy} onSelect={() => setDialog("discard")}>{discardLabel}</MenuItem>}
        </MenuButton>
      </div>
      {problem && <Refused text={problem} />}
      <div className="review-body">
        {narrow ? (
          <div className="review-strip">
            {checkedLine}
            <div className="strip-checks">{checks}{comments}</div>
            {refusal}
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
              {refusal}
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
        {!narrow && <TextAction className="review-discard" disabled={busy} onClick={() => setDialog("discard")}>{discardLabel}</TextAction>}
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
          <p>This stops <code>{role}</code> and removes its copy. Undo brings back its {plural(data.ahead, "change")}{data.container ? "" : " and its unsaved edits"} until {until}, from its row in Activity.
            {data.container && " Its unsaved edits are deleted for good, because it works in a container."}</p>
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
            <Key disabled={busy} onClick={() => void merge()}>{tests === "bad" && failing ? `Merge with ${plural(failing, "failing test")}` : "Merge anyway"}</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Not yet</Key>
          </>}>
          <p>{tests === "bad" && failing ? `${failing} of ${ran} tests fail. ` : ""}Merging also stops <code>{role}</code> and cleans up its copy. You can undo this until {until}, from its row in Activity.</p>
        </Sheet>
      )}
      {sent && <Notice key={sent} ms={6000} onDone={() => setSent("")}>{sent}</Notice>}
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
