import { useEffect, useState } from "react";
import { reviewSetTestCommand, reviewTestCommand } from "./bridge";
import { Key, PLAIN_TEXT, TextAction } from "./ui";
import { errorText } from "./format";

type Suggest = { command: string; runs: number };

/** What the agent is told when tests failed on its work and the newer branch together: they may pass in its own copy. */
export const ranTogether = (branch?: string) => branch
  ? ` The tests ran on your work combined with the latest \`${branch}\`, so they may still pass in your copy: run \`git rebase ${branch}\` there first.` : "";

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
          <Key kind="primary" size="sm" disabled={busy} onClick={() => save(suggest.command)}>Use <code>{suggest.command}</code></Key>
          <TextAction size="sm" align="start" disabled={busy} onClick={() => setTyping(true)}>Another command</TextAction>
        </div>
      )}
      {!field && <p className="test-question-runs">The agents ran it {suggest.runs === 1 ? "once" : `${suggest.runs} times`} today.</p>}
      {problem && <p className="test-question-problem" role="alert">{problem}</p>}
    </div>
  );
}
