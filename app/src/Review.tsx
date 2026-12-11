import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  computeNewLineNumber, computeOldLineNumber, Decoration, Diff, getChangeKey, getCollapsedLinesCountBetween, Hunk, isDelete,
  isInsert, parseDiff, type ChangeData, type HunkData,
} from "react-diff-view";
import "react-diff-view/style/index.css";
import {
  agentWork, isNotAvailableYet, openLink, reviewAsk, reviewCompare, reviewConflicts, reviewDiscard, reviewEditor, reviewGet, reviewMerge, reviewNote, reviewPullRequest,
  reviewSetAsideAndMerge, reviewUnsaved, reviewerStep,
  type Fact, type MergeResult, type ReviewCheck, type ReviewData, type ReviewNote, type ReviewerStep, type ReviewView,
} from "./bridge";
import Details, { splitDetail } from "./Details";
import { EvidenceNote } from "./EvidenceNote";
import { PreviewGroup, usePreviews } from "./Preview";
import { TestQuestion, testsSub } from "./ReviewTests";
import { PLAIN_TEXT, AssiemeBadge, Key, MenuButton, MenuItem, Sheet, Spinner, TextAction } from "./ui";
import "./Review.css";

const Refused = ({ text }: { text: string }) => {
  const { message, detail } = splitDetail(text);
  return <div className="refused">{message} <Details text={detail} /></div>;
};
const NOT_YET = "This action isn’t available yet. Update Assieme to use it.";
const words = (e: unknown) => (isNotAvailableYet(e) ? NOT_YET : e instanceof Error ? e.message : String(e));
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The dark notice from Paper "v2 — Board: after merge". It goes by itself after `ms`. */
export function Notice({ children, ms, onDone, action }: {
  children: ReactNode;
  ms: number;
  onDone: () => void;
  action?: ReactNode;
}) {
  const done = useRef(onDone);
  done.current = onDone;
  useEffect(() => {
    const t = setTimeout(() => done.current(), ms);
    return () => clearTimeout(t);
  }, [ms]); // a new message gets a new `key`; a re-render must not restart the wait
  return (
    <div className="notice" role="status">
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true"><path d="M3 8.5l3 3 7-7" fill="none" stroke="var(--color-working)" strokeWidth="2" strokeLinecap="round" /></svg>
      <div className="notice-text">{children}</div>
      {action}
    </div>
  );
}

/** Paper marks a check that was not run, like a note, with "!"; a running one shows the spinner. */
const MARKS: Record<ReviewCheck["state"], ReactNode> = { ok: "✓", bad: "✕", warn: "!", running: <Spinner label={null} />, none: "!" };

/** File names inside a check's words are set in the code face, as in Paper. */
function rich(id: string, text: string): ReactNode {
  const conflicts = id === "conflicts" && text.match(/^(Conflicts with \S+ in )(.+)$/);
  if (conflicts) return <>{conflicts[1]}<code>{conflicts[2]}</code></>;
  const also = text.match(/^(\S+) also changed (.+)$/);
  if (also) return <><code>{also[1]}</code> also changed <code>{also[2]}</code></>;
  return text;
}

function CheckRow({ check, links, sub }: { check: ReviewCheck; links?: ReactNode; sub?: ReactNode }) {
  return (
    <>
      <div className={`check check-${check.state}`}>
        <span className="check-mark" aria-label={{ ok: "Passed", bad: "Problem", warn: "Note", running: "Running", none: "Not checked" }[check.state]}>{MARKS[check.state]}</span>
        <div className="check-body"><span>{rich(check.id, check.text)}{sub}</span>{links}</div>
      </div>
      {check.detail && <pre className="check-detail">{check.detail}</pre>}
    </>
  );
}

function NoteCard({ note, role, away, busy, onAct }: {
  note: ReviewNote;
  role: string;
  away: boolean;
  busy: boolean;
  onAct: (id: string, action: "fix" | "ignore") => void;
}) {
  return (
    <div className="note">
      <div className="note-head"><span className="mono">{note.author}</span> on line {note.line}{away ? ", which this change no longer includes" : ""}</div>
      <div className="note-text">{note.text}</div>
      <div className="note-actions">
        <Key size="sm" disabled={busy} onClick={() => onAct(note.id, "fix")}>Ask {role} to fix it</Key>
        <TextAction className="note-ignore" disabled={busy} onClick={() => onAct(note.id, "ignore")}>Ignore</TextAction>
      </div>
    </div>
  );
}

/** One line number per row, as in Paper: deleted lines keep their old number, the rest show their new one. */
function gutter({ change, side }: { change: ChangeData; side: "old" | "new" }) {
  if (side === "old") return null;
  return isDelete(change) ? computeOldLineNumber(change) : computeNewLineNumber(change);
}

function firstLine(hunks: HunkData[]): number | undefined {
  const changes = hunks.flatMap((h) => h.changes);
  return computeNewLineNumber(changes.find(isInsert) ?? changes[0]) || undefined;
}

/** Git ends a path that has spaces with a tab on its ---/+++ lines. */
const samePath = (a: string, b: string) => a.trimEnd() === b;
const fileIn = (files: ReturnType<typeof parseDiff>, path: string) =>
  files.find((f) => samePath(f.newPath, path)) ?? files.find((f) => samePath(f.oldPath, path));

function DiffTable({ file, hunks, widgets, selected = [] }: {
  file: ReturnType<typeof parseDiff>[number];
  hunks: HunkData[];
  widgets: Record<string, ReactNode>;
  selected?: string[];
}) {
  return (
    <Diff viewType="unified" diffType={file.type} hunks={hunks} widgets={widgets} renderGutter={gutter} selectedChanges={selected}
          className="review-diff">
          {(hs) => hs.flatMap((h, i) => {
            const hidden = i ? getCollapsedLinesCountBetween(hs[i - 1], h) : 0;
            return [
              ...(hidden > 0 ? [
                <Decoration key={`gap-${h.content}`} className="unchanged">
                  <span className="unchanged-mark">⋯</span>
                  <span>{plural(hidden, "unchanged line")}</span>
                </Decoration>,
              ] : []),
              <Hunk key={h.content} hunk={h} />,
            ];
          })}
    </Diff>
  );
}

/** A check's view (conflicts, a comparison, unsaved changes): git's diff, file by file. */
function ViewPane({ view, onBack }: { view: ReviewView; onBack: () => void }) {
  const files = useMemo(() => {
    try {
      return parseDiff(view.diff);
    } catch {
      return [];
    }
  }, [view.diff]);
  return (
    <>
      <div className="view-head"><strong>{view.title}</strong><span className="grow" /><TextAction onClick={onBack}>Back to the changes</TextAction></div>
      {view.files.length > 0 && <p className="view-files">{view.files.join(", ")}</p>}
      <div className="diff-area">
        {files.length === 0 ? <p className="diff-message">This change has no lines to show.</p> : files.map((f) => (
          <div key={`${f.oldPath}>${f.newPath}`}>
            <div className="file-head"><span className="file-name">{f.newPath === "/dev/null" ? f.oldPath : f.newPath}</span></div>
            <DiffTable file={f} hunks={f.hunks} widgets={{}} />
          </div>
        ))}
      </div>
    </>
  );
}

/** A step a note's citation opened: its number and time, what it did, and the end of its output. */
type OpenStep = ReviewerStep & { n: number; when: string | null };
const RAN = ["Bash", "exec_command"];
const EDITED = ["Edit", "Write", "MultiEdit", "NotebookEdit", "apply_patch"];

/** Paper "Main window: a step opened from the evidence note (row D, 8 Dec)", in place of the diff. */
function StepPane({ step, onBack }: { step: OpenStep; onBack: () => void }) {
  const back = useRef(onBack);
  back.current = onBack;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // a sheet or menu open over the review owns Esc
      if (e.key !== "Escape" || e.defaultPrevented || document.querySelector('[aria-modal="true"], [role="menu"]')) return;
      back.current();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  const title = step.title === undefined ? null
    : RAN.includes(step.title) ? "Ran a command" : EDITED.includes(step.title) ? "Edited a file" : step.title;
  return (
    <>
      <div className="step-head">
        <button type="button" className="step-back" onClick={onBack}>‹ Changes</button>
        <span className="crumb-sep">/</span>
        <strong>Step {step.n}</strong>
        {(step.at ?? step.when) && <span className="step-at">{step.at ?? step.when}</span>}
      </div>
      <div className="step-area">
        {title === null ? <p className="step-missing">Assieme could not find this step</p> : (
          <>
            <div className="step-title">
              <h2>{title}</h2>
              {step.command && <code>{step.command}</code>}
            </div>
            {step.output && <pre className="step-output">{step.output}</pre>}
          </>
        )}
        <p className="step-foot">The step as the agent's session recorded it: the last 4,000 characters of its output, with keys hidden. Esc or ‹ Changes goes back to the diff.</p>
      </div>
    </>
  );
}

function FileDiff({ data, path, line, busy, onNote }: {
  data: ReviewData;
  path: string;
  line?: number; // a citation's line: marked and scrolled to
  busy: boolean;
  onNote: (id: string, action: "fix" | "ignore") => void;
}) {
  const area = useRef<HTMLDivElement>(null);
  const parsed = useMemo(() => {
    try {
      return parseDiff(data.diff);
    } catch {
      return null; // the file list and Open in editor still work
    }
  }, [data.diff]);
  const file = parsed ? fileIn(parsed, path) : undefined;
  const notes = data.notes.filter((n) => n.file === path);
  const hunks = file?.hunks ?? [];
  const changes = hunks.flatMap((h) => h.changes);
  const widgets: Record<string, ReactNode> = {};
  const away: ReviewNote[] = [];
  for (const note of notes) {
    const change = changes.find((c) => !isDelete(c) && computeNewLineNumber(c) === note.line);
    if (!change) away.push(note);
  }
  for (const change of changes) {
    const here = isDelete(change) ? [] : notes.filter((n) => n.line === computeNewLineNumber(change));
    if (here.length)
      widgets[getChangeKey(change)] = here.map((n) => <NoteCard key={n.id} note={n} role={data.role} away={false} busy={busy} onAct={onNote} />);
  }
  // a new line first; a deleted file has only old lines
  const cited = !line ? undefined : changes.find((c) => !isDelete(c) && computeNewLineNumber(c) === line)
    ?? changes.find((c) => isDelete(c) && computeOldLineNumber(c) === line);
  const selected = cited ? [getChangeKey(cited)] : [];
  useEffect(() => {
    area.current?.querySelector(".diff-code-selected")?.scrollIntoView?.({ block: "center" });
  }, [path, line]);
  const info = data.files.find((f) => f.path === path);
  const message = !parsed ? "This diff couldn't be read. Open the file in your editor."
    : info?.binary ? "This is a binary file, so its changes can’t be shown here."
    : !hunks.length ? "No lines changed in this file." : null;
  return (
    <div className="diff-area" ref={area}>
      {away.map((n) => <NoteCard key={n.id} note={n} role={data.role} away busy={busy} onAct={onNote} />)}
      {message ? <p className="diff-message">{message}</p> : file && (
        <DiffTable file={file} hunks={hunks} widgets={widgets} selected={selected} />
      )}
    </div>
  );
}

type Dialog = "ask" | "discard" | "merge" | null;

/** The brain's refusal when the project folder has the person's own edits in the files the merge touches. */
const UNSAVED_REFUSAL = /uncommitted changes in the same files/;

/** Review, from Paper "Review: states" and "Main window: review in the panel": one agent's copy, its checks and diff,
 *  and what to do with it. */
export default function Review({ team, role, pollMs = 5000, from = role, onBack, onMerged, onDiscarded }: {
  team: string;
  role: string;
  pollMs?: number;
  from?: string;
  onBack: () => void;
  onMerged: (result: MergeResult) => void;
  onDiscarded: (text: string) => void;
}) {
  const [data, setData] = useState<ReviewData | null>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [problem, setProblem] = useState("");
  const [sent, setSent] = useState("");
  const [dialog, setDialog] = useState<Dialog>(null);
  const [request, setRequest] = useState("");
  const [busy, setBusy] = useState(false);
  const [title, setTitle] = useState<string | null>(null); // the agent's task, from its board card
  const [checkedAt, setCheckedAt] = useState("");
  const [view, setView] = useState<ReviewView | OpenStep | null>(null);
  const [cited, setCited] = useState<{ file: string; line: number } | null>(null); // the diff line a note's citation opened
  const [agentTests, setAgentTests] = useState<Fact | undefined>(); // the evidence note's tests fact: the agent's last run
  const refresh = useRef<() => void>(() => {});
  const loaded = useRef(false);
  const forced = useRef(false); // the merge that was refused was sent with Merge anyway: the retry keeps that
  const pv = usePreviews(pollMs);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const poll = async () => {
      clearTimeout(timer);
      try {
        const d = await reviewGet(team, role, !loaded.current);
        if (!stopped) {
          if (!loaded.current) setProblem(""); // an action's refusal stays; only a failed first load clears here
          loaded.current = true;
          setData(d);
          setCheckedAt(new Date().toTimeString().slice(0, 5));
        }
      } catch (e) {
        if (!stopped && !loaded.current) setProblem(words(e)); // later blips: the last good view stays
      }
      if (!stopped) timer = setTimeout(poll, pollMs);
    };
    refresh.current = () => void poll();
    void poll();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [team, role, pollMs]);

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
      refresh.current();
    } finally {
      setBusy(false);
    }
  };

  // Paper "Main window: review in the panel": back to the agent, then the branch.
  const crumbs = (
    <div className="crumbs">
      <button type="button" className="crumb" onClick={onBack}>‹ <span className="mono">{from}</span></button>
      <span className="crumb-sep">/</span>
      <strong>{title ?? data?.project ?? team}</strong>
    </div>
  );
  if (!data)
    return (
      <div className="review">
        <div className="review-bar-wrap"><div className="review-bar">{crumbs}</div></div>
        {problem && <Refused text={problem} />}
      </div>
    );

  const file = data.files.find((f) => f.path === picked) ?? data.files[0];
  const check = (id: string) => data.checks.find((c) => c.id === id);
  const blocked = check("conflicts")?.state === "bad" || !!check("uncommitted") || data.ahead === 0;
  const tests = check("tests")?.state;
  const working = data.agent.working;
  const merge = () => {
    forced.current = dialog === "merge";
    return act(async () => onMerged(await reviewMerge(team, role, data.tip, forced.current)));
  };
  const setAside = () => act(async () => onMerged(await reviewSetAsideAndMerge(team, role, data.tip, forced.current)));
  const open = data.notes.length; // reviewer comments not yet sent or ignored
  const note = (id: string, action: "fix" | "ignore") => act(async () => {
    await reviewNote(team, role, id, action);
    if (action === "fix") setSent(`Sent the note to ${role}.`);
    refresh.current();
  });
  const fixAll = () => act(async () => {
    for (const n of data.notes) await reviewNote(team, role, n.id, "fix");
    setSent(open === 1 ? `Sent the note to ${role}.` : `Sent ${open} notes to ${role}.`);
    refresh.current();
  });
  const show = (get: () => Promise<ReviewView | OpenStep>) => act(async () => setView(await get()));
  const pick = (path: string) => { setView(null); setCited(null); setPicked(path); };
  const pullRequest = () => act(async () => {
    const pr = await reviewPullRequest(team, role);
    if (pr.url) await openLink(pr.url);
    setSent(pr.url ? `The pull request is open: ${pr.url}` : pr.detail ?? "");
  });
  const link = (text: string, onClick: () => void) => <button type="button" className="check-link" disabled={busy} onClick={onClick}>{text}</button>;
  /** The follow-up under a check that needs one. */
  const follow = (c: ReviewCheck): ReactNode => {
    if (c.id === "tests" && c.state === "bad") return link(`Ask ${role} to fix it`, () => setDialog("ask"));
    if (c.id === "conflicts" && c.state === "bad") return link("Show conflicts ›", () => void show(() => reviewConflicts(team, role)));
    if (c.id === "uncommitted") return link("Show unsaved changes ›", () => void show(() => reviewUnsaved(team, role)));
    return null;
  };
  const unsaved = UNSAVED_REFUSAL.test(problem);
  const showStep = (row: number, n: number, when: string | null) =>
    void show(async () => ({ ...await reviewerStep(team, role, data.tip, row), n, when }));

  return (
    <div className="review">
      <div className="review-bar-wrap">
        <div className="review-bar">
          {crumbs}
          {open > 0 && <Key kind="primary" disabled={busy} onClick={fixAll}>Ask {role} to fix {plural(open, "comment")}</Key>}
          <Key kind={open ? "secondary" : "primary"} disabled={busy || blocked}
            onClick={() => (tests === "bad" || tests === "running" || working ? setDialog("merge") : void merge())}>
            Merge into {data.base}
          </Key>
          <TextAction disabled={busy} onClick={() => setDialog("discard")}>Discard changes</TextAction>
          <MenuButton label="•••" className="more" ariaLabel="More" align="end" width={240}>
            <MenuItem onSelect={() => setDialog("ask")}>Ask for changes</MenuItem>
            <MenuItem disabled={busy || data.ahead === 0} onSelect={() => void pullRequest()}>Open pull request</MenuItem>
          </MenuButton>
        </div>
        <p className="merge-caption">Merging stops <code>{role}</code> and cleans up its copy. You can undo it for 24 hours.</p>
      </div>
      {unsaved ? (
        <div className="refused" role="alert">
          <span>Your project folder has unsaved changes in the same files. Save them or set them aside, then merge again.</span>
          <Key size="sm" disabled={busy} onClick={() => void setAside()}>Set them aside and merge</Key>
        </div>
      ) : problem && <Refused text={problem} />}
      <div className="review-body">
        <aside className="review-side">
          <div className="side-group title">
            {title ? <h1 className="task">{title}</h1> : <h1>{role}</h1>}
            <div className="by">By <code>{role}</code>, on its own copy<br />{plural(data.ahead, "change")} · {plural(data.files.length, "file")}</div>
          </div>
          <div className="side-group">
            {checkedAt && <div className="checked"><AssiemeBadge /><span>Checked by Assieme at {checkedAt}</span></div>}
            {data.checks.map((c) => c.id === "own-files" && c.state === "warn"
              ? c.text.split("; ").map((seg) => {
                const other = seg.match(/^(\S+) also changed/)?.[1];
                return <CheckRow key={seg} check={{ ...c, text: seg }}
                  links={other && link(`Compare with ${other} ›`, () => void show(() => reviewCompare(team, role, other)))} />;
              })
              : c.id === "tests" && c.ask ? <TestQuestion key={c.id} team={team} onSet={() => refresh.current()} />
              : <CheckRow key={c.id} check={c} links={follow(c)} sub={c.id === "tests" ? testsSub(c, role, agentTests, showStep) : undefined} />)}
            {open > 0 && (
              <div className="check check-warn">
                <span className="check-mark">!</span>
                <div className="check-body"><span>{open === 1 ? "1 reviewer comment open" : `${open} reviewer comments open`}</span>
                  {link("Show ›", () => pick(data.notes[0].file))}</div>
              </div>
            )}
          </div>
          <EvidenceNote key={data.tip} team={team} role={role} tip={data.tip} stepOpen={!!view && !("diff" in view)}
            onShowStep={showStep}
            onShowDiff={(path, line) => { pick(path); setCited({ file: path, line }); }}
            onNote={(n) => setAgentTests(n?.facts.find((f) => f.kind === "tests"))} onTestsStarted={() => refresh.current()} />
          <PreviewGroup team={team} role={role} pv={pv} />
          <div className="side-group files">
            <h2>Files</h2>
            {data.files.map((f) => (
              <button key={f.path} type="button" className={`file${f === file ? " on" : ""}`} aria-current={f === file}
                onClick={() => pick(f.path)}>
                <span className="file-path">{f.path}</span>
                <span className="count">{f.add > 0 && <i className="add">+{f.add}</i>} {f.del > 0 && <i className="del">−{f.del}</i>}</span>
              </button>
            ))}
            {data.files.length === 0 && <p className="nothing">No changes yet.</p>}
          </div>
        </aside>
        <main className="review-main">
          {view ? ("diff" in view ? <ViewPane view={view} onBack={() => setView(null)} /> : <StepPane step={view} onBack={() => setView(null)} />) : (
            <>
              {data.too_big && <p className="diff-message">This diff is too big to show here. Open it in your editor.</p>}
              {file && (
                <>
                  <div className="file-head">
                    <span className="file-name">{file.path}</span>
                    <span className="count">{file.add > 0 && <i className="add">+{file.add}</i>} {file.del > 0 && <i className="del">−{file.del}</i>}</span>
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

      {dialog === "ask" && (
        <Sheet title={<>What should <code>{role}</code> change?</>} onClose={() => !busy && setDialog(null)}
          actions={<>
            <TextAction disabled={busy} onClick={() => setDialog(null)}>Cancel</TextAction>
            <Key kind="primary" disabled={busy || !request.trim()} onClick={() => act(async () => {
              const r = await reviewAsk(team, role, request);
              setRequest("");
              setSent(r.restarted ? `${role} started again with your request.` : `Sent to ${role}.`);
              refresh.current();
            })}>Send to {role}</Key>
          </>}>
          <textarea {...PLAIN_TEXT} className="review-ask" aria-label="Your request" autoFocus rows={4} value={request}
            onChange={(e) => setRequest(e.target.value)} />
        </Sheet>
      )}
      {dialog === "discard" && (
        <Sheet title={<>Discard <code>{role}</code>’s work?</>} onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy} onClick={() => act(async () => {
              const r = await reviewDiscard(team, role, data.tip);
              onDiscarded(r.problem ?? `Discarded ${role}'s work.`);
            })}>Discard</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Keep it</Key>
          </>}>
          <p>This stops <code>{role}</code> and removes its copy, including its {plural(data.ahead, "change")} and any unsaved edits.</p>
        </Sheet>
      )}
      {dialog === "merge" && (
        <Sheet title={tests === "bad" ? "The tests fail in this copy" : tests === "running" ? "The tests are still running" : <><code>{role}</code> is still working</>}
          onClose={() => !busy && setDialog(null)}
          actions={<>
            <Key disabled={busy} onClick={() => void merge()}>Merge anyway</Key>
            <Key kind="primary" disabled={busy} onClick={() => setDialog(null)}>Not yet</Key>
          </>}>
          <p>Merging also stops <code>{role}</code> and cleans up its copy.</p>
        </Sheet>
      )}
      {sent && <Notice key={sent} ms={6000} onDone={() => setSent("")}>{sent}</Notice>}
      {pv.sheet}
    </div>
  );
}
