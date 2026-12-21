import { type Settings as Values } from "../bridge";
import { Toggle } from "../ui";
import { Head, Row } from "./parts";

export function Notifications({ values, set }: { values: Values; set: (k: string, v: unknown) => void }) {
  const rows = [
    ["needs_you", "When an agent needs you", `A question, a permission prompt, a plan to approve, or no saved edit or passing test for ${values.thresholds?.quiet_minutes ?? 10} min (Settings › Fixes).`],
    ["stalls", "When a team stalls", "Agents are waiting on each other and no agent is moving."],
    ["finished", "When work finishes, or a fix didn’t work", "Ready to review, an agent stopped after two failed tries (Team rules › Know when to stop), or Assieme paused an agent after a fix."],
  ] as const;
  return (
    <>
      <Head title="Notifications">A Mac notification when an agent needs you or makes no progress, when a team stalls, when work finishes, or when a fix didn’t work. Routine progress and fixes that worked never notify.</Head>
      <div className="set-list">
        {rows.map(([key, title, sub]) => (
          <Row key={key} title={title} sub={sub}>
            <Toggle label={title} checked={values.notify[key]} onChange={(on) => set(`notify.${key}`, on)} />
          </Row>
        ))}
      </div>
    </>
  );
}
