import { useEffect, useState, type ReactNode } from "react";
import { reviewSetTestCommand, reviewTestCommand, type ClaimCheck } from "./bridge";
import { Key, PLAIN_TEXT, TextAction } from "./ui";
import { andList, errorText } from "./format";

type Suggest = { command: string; runs: number };

/** What the agent is told when tests failed on its work and the newer branch together: they may pass in its own copy. */
export const ranTogether = (branch?: string) => branch
  ? ` The tests ran on your work combined with the latest \`${branch}\`, so they may still pass in your copy: run \`git rebase ${branch}\` there first.` : "";

/** A branch as the person reads it; null for a full commit id, which stands for a starting branch that is gone. */
export const branchName = (base?: string | null): ReactNode => (base && !/^([0-9a-f]{40}|[0-9a-f]{64})$/i.test(base) ? <code>{base}</code> : null);

/** Every test that failed fails on main too: the merge needs no question. */
export const covered = (c?: ClaimCheck | null) => c?.state === "matches" && !!c.covers;

/** How many tests failed on the branch besides the ones that fail on main too; 0 when none did or it is not known. */
export const besides = (c?: ClaimCheck | null) => (c?.state === "matches" && !c.covers && c.others) || 0;

/** What the run on main adds after "3 of 212 tests fail", the same on the finished card and in Review. `failed`: how many
 *  failed here, 0 when that is not known. Null while it runs, or when it could not tell. */
export function onMain(c: ClaimCheck | null | undefined, failed: number, role: string, base?: string | null): ReactNode {
  const main = branchName(base) ?? "the starting branch";
  if (covered(c)) return <>, on {main} too</>;
  if (besides(c) && c?.both && failed > 0) return <>, {c.both} of them on {main} too</>;
  if (c?.state === "mismatch") return c.same ? <>, but not on {main}</> : <>, and one that <code>{role}</code> named passes on {main}</>;
  return null;
}

/** What the agent is asked to fix: with tests that also fail on main, only the others. */
export function toFix(c?: ClaimCheck | null): string {
  const others = besides(c), tests = c?.tests ?? [];
  if (!others) return "Please fix this and commit.";
  return `${andList(tests.map((t) => `\`${t}\``))} also ${tests.length === 1 ? "fails" : "fail"} on main. Please fix the other ${others === 1 ? "one" : others} and commit.`;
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
          <Key kind="primary" size="sm" disabled={busy} onClick={() => save(suggest.command)}>Use <code>{suggest.command}</code></Key>
          <TextAction size="sm" align="start" disabled={busy} onClick={() => setTyping(true)}>Another command</TextAction>
        </div>
      )}
      {!field && <p className="test-question-runs">The agents ran it {suggest.runs === 1 ? "once" : `${suggest.runs} times`} today.</p>}
      {problem && <p className="test-question-problem" role="alert">{problem}</p>}
    </div>
  );
}
