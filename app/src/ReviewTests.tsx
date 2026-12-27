import { useEffect, useState, type ReactNode } from "react";
import { reviewSetTestCommand, reviewTestCommand, type Fact, type ReviewCheck } from "./bridge";
import { Key, PLAIN_TEXT, TextAction } from "./ui";
import { errorText, didNotFinish } from "./format";

type Suggest = { command: string; runs: number };

/** What the agent is told when tests failed on its work and the newer branch together: they may pass in its own copy. */
export const ranTogether = (branch?: string) => branch
  ? ` The tests ran on your work combined with the latest \`${branch}\`, so they may still pass in your copy: run \`git rebase ${branch}\` there first.` : "";

/** The second line of the one Tests line (Paper "Evidence note: one Tests line…", 11 Dec): what Assieme ran, then the
 *  agent's last run with its step. When the two disagree, one sentence in the note colour says so. */
export function testsSub(c: ReviewCheck, role: string, agent: Fact | undefined,
  onStep: () => void): ReactNode {
  const theirs = agent?.state === "passed" || agent?.state === "failed" ? agent.state : null;
  const mine = c.state === "ok" ? "passed" : c.state === "bad" && !didNotFinish(c) ? "failed" : null;
  if (mine && theirs && mine !== theirs) {
    const total = (c.passed ?? 0) + (c.failed ?? 0);
    const counts = total > 0 ? ` ${mine === "failed" ? c.failed : c.passed} of ${total}` : "";
    return <span className="check-sub differ">Assieme’s run {c.with && <>together with <code>{c.with}</code> </>}{mine}{counts}; <code>{role}</code>’s last run {theirs}</span>;
  }
  const cite = agent?.cites[0];
  const step = cite && cite.row !== null && cite.step
    ? <button type="button" className="check-step" onClick={onStep}>step {cite.step}</button>
    : null;
  const parts: ReactNode[] = [];
  if ((mine || c.none_ran || c.unfinished) && (c.command || c.with)) parts.push(<>Assieme ran {c.command ? <code>{c.command}</code> : "the tests"}{c.with && <> together with <code>{c.with}</code></>}</>);
  if (theirs) parts.push(<><code>{role}</code>’s last run {theirs}{mine === theirs ? " too" : ""}{step && <>, {step}</>}</>);
  if (!parts.length) return null;
  return <span className="check-sub">{parts.map((p, i) => <span key={i}>{i > 0 && " · "}{p}</span>)}</span>;
}

/** Asked once per team when no test command was found: the command its agents ran most today, or another. */
export function TestQuestion({ team, onSet }: { team: string; onSet: () => void }) {
  const [suggest, setSuggest] = useState<Suggest | null | undefined>(undefined); // undefined while it is read
  const [typing, setTyping] = useState(false);
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  useEffect(() => {
    let stopped = false;
    reviewTestCommand(team).then((r) => !stopped && setSuggest(r.suggest), () => !stopped && setSuggest(null));
    return () => { stopped = true; };
  }, [team]);
  const save = (command: string) => {
    setBusy(true);
    setProblem("");
    reviewSetTestCommand(team, command).then(onSet, (e: unknown) => setProblem(errorText(e)))
      .finally(() => setBusy(false));
  };
  if (suggest === undefined) return null;
  const field = typing || !suggest;
  return (
    <div className="test-question">
      <p className="test-question-ask">Which command runs this team’s tests?</p>
      {field ? (
        <form className="test-question-row" onSubmit={(e) => { e.preventDefault(); if (text.trim()) save(text.trim()); }}>
          <input {...PLAIN_TEXT} className="test-question-input" aria-label="Test command" autoFocus={typing}
            placeholder="Such as just check" value={text} onChange={(e) => setText(e.target.value)} />
          <Key size="sm" type="submit" disabled={busy || !text.trim()}>Use it</Key>
        </form>
      ) : (
        <div className="test-question-row">
          <Key size="sm" disabled={busy} onClick={() => save(suggest.command)}>Use <code>{suggest.command}</code></Key>
          <TextAction disabled={busy} onClick={() => setTyping(true)}>Another command</TextAction>
        </div>
      )}
      {!field && <p className="test-question-runs">The agents ran it {suggest.runs === 1 ? "once" : `${suggest.runs} times`} today.</p>}
      {problem && <p className="test-question-problem" role="alert">{problem}</p>}
    </div>
  );
}
