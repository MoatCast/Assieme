import { type Settings as Values } from "../bridge";
import { Toggle } from "../ui";
import { Head, Row } from "./parts";

export function Privacy({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const keeps = [
    ["Activity", "Which agent, what was done and why. Not what your agents said or asked."],
    ["Messages that can wait", "Held as written until delivered, then removed."],
    ["Suggested answers", "Assieme keeps them in memory for 1 day. Claude Code or Codex logs the question as it logs any session."],
    ["Agent reports and drafts", "What an agent reported when it was blocked, until it continues. A team an assistant drafted, until it starts or for 24 hours."],
    ["Your assistants", "Once connected, an assistant can read your agents’ terminals when asked. What it reads goes wherever it normally sends your work."],
  ];
  return (
    <>
      <Head title="Privacy">Assieme runs on this Mac and has no server of its own. It reads the logs Claude Code and Codex already save. Suggested answers go through your own Claude Code or Codex, so your agent’s question goes wherever those normally send your work.</Head>
      <div className="set-list">
        <Row title="Show commands in full" sub="When off, you see only program and file names. Commands can hold secrets.">
          <Toggle label="Show commands in full" checked={values.show_commands} onChange={(on) => set("show_commands", on)} />
        </Row>
      </div>
      <div className="set-block">
        <div className="set-sub small"><h2>What Assieme keeps</h2></div>
        <div className="set-list">
          {keeps.map(([title, sub]) => <Row key={title} title={title} sub={sub} />)}
        </div>
      </div>
    </>
  );
}
