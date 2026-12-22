import { useState } from "react";
import { activityClear, type Settings as Values } from "../bridge";
import { errorText } from "../format";
import { Key, Sheet, Toggle } from "../ui";
import { Head, Row } from "./parts";

/** Paper "Settings: privacy": the Clear activity question. A plain sheet: the entries can't come back. */
function ClearActivity({ onClose }: { onClose: () => void }) {
  const [error, setError] = useState("");
  const clear = async () => {
    try {
      await activityClear();
      onClose();
    } catch (e) {
      setError(errorText(e));
    }
  };
  return (
    <Sheet title="Clear activity?" size="sm" onClose={onClose}
      actions={<><Key onClick={clear}>Clear activity</Key><Key kind="primary" onClick={onClose}>Keep it</Key></>}>
      <p className="set-empty">This removes every entry in Activity: which agent did what, why, and the answers you gave. It can’t be undone.</p>
      {error && <p className="set-error">{error}</p>}
    </Sheet>
  );
}

export function Privacy({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const [clearing, setClearing] = useState(false);
  const keeps: [string, string, React.ReactNode?][] = [
    ["Activity: last 30 days", "Which agent, what was done and why, your answers to agents’ questions and the titles of their tasks. Not what your agents said or asked. Older entries are removed.",
      <Key key="clear" size="sm" onClick={() => setClearing(true)}>Clear activity…</Key>],
    ["Agent logs", "What Claude Code and Codex agents report as they work: commands, errors and closing messages, used to spot a stuck agent. They stay on this Mac, in ~/.local/state/assieme. Clear activity doesn’t remove them."],
    ["Messages with no new work", "Held as written until delivered, then removed."],
    ["Suggested answers", "Assieme keeps them in memory for 1 day. Claude Code or Codex logs the question as it logs any session."],
    ["Agent reports and drafts", "What an agent reported when it was blocked, until it continues. A team drafted in another app (Claude, ChatGPT or a Claude Code session), until it opens in New team."],
    ["Use Assieme from other apps", "Once connected, those apps can read your agents’ terminals when asked. What they read goes wherever they normally send your work."],
  ];
  return (
    <>
      <Head title="Privacy">Assieme runs on this Mac and has no server of its own. It reads the logs Claude Code and Codex already save. Suggested answers go through your own Claude Code or Codex, so your agent’s question goes wherever those normally send your work.</Head>
      <div className="set-list">
        <Row title="Show commands in full" sub="When off, you see only program and file names. Commands can hold secrets.">
          <Toggle label="Show commands in full" checked={values.show_commands} onChange={(on) => set("show_commands", on)} />
        </Row>
      </div>
      <div className="set-block flush">
        <div className="set-sub small"><h2>What Assieme keeps</h2></div>
        <div className="set-list">
          {keeps.map(([title, sub, action]) => <Row key={title} title={title} sub={sub}>{action}</Row>)}
        </div>
      </div>
      {clearing && <ClearActivity onClose={() => setClearing(false)} />}
    </>
  );
}
